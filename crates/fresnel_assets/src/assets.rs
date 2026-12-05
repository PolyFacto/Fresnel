//! The asset manager: loads assets in the background, and keeps them for their handles.
//!
//! A thread of its own, the loader thread, reads the files: reading blocks, and a job must not
//! block. It reads every file asked for since its last batch, then decodes them in parallel, one
//! job per file, in a scope of the job system. The decoded assets go back to the [`Assets`]
//! through a channel, and [`Assets::update`] stores them, so that reading an asset takes no lock.

use std::any::TypeId;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::iter;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};

use fresnel_jobs::JobSystem;

use crate::handle::Handle;
use crate::image::ImageLoader;
use crate::loader::{AnyAsset, Asset, AssetLoader, ErasedLoader, LoadError};

/// Name of the loader thread, in Tracy and in the panic messages.
const LOADER_THREAD_NAME: &str = "assets";

/// The settings of an [`Assets`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetConfig {
    /// The folder the paths given to [`Assets::load`] are relative to.
    pub root: PathBuf,
}

impl AssetConfig {
    /// Settings with the given root folder.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

/// Where the load of an asset stands, given by [`Assets::state`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LoadState {
    /// The file is being read or decoded.
    Loading,
    /// The asset is loaded: [`Assets::get`] gives it.
    Loaded,
    /// The load failed: [`Assets::error`] says why.
    Failed,
}

/// The assets of a game: loads them from files in the background, and keeps them for their
/// [`Handle`]s.
///
/// [`Assets::load`] returns a handle right away, and the file is read and decoded in the
/// background, on the job system. [`Assets::update`], called once per frame, stores the assets
/// loaded since its last call. An asset stays loaded as long as the `Assets` exists.
///
/// Each type of asset is read by the [`AssetLoader`]s registered for it, chosen by the extension
/// of the file. [`Assets::new`] registers the [`ImageLoader`] of PNG images; other crates
/// register their own with [`Assets::register_loader`].
///
/// Dropping the `Assets` cancels the loads that have not started yet, and waits for the others.
pub struct Assets {
    root: PathBuf,
    loaders: HashMap<(TypeId, String), Arc<dyn ErasedLoader>>,
    handles: HashMap<(TypeId, PathBuf), u32>,
    /// The state of each asset, by index.
    entries: Vec<Entry>,
    /// The path of each asset, relative to `root`, by index.
    paths: Vec<PathBuf>,
    /// Taken on drop, which closes the channel and stops the loader thread.
    requests: Option<Sender<Request>>,
    /// In a mutex only so that `Assets` is `Sync`: it is read through `&mut self`, without
    /// locking.
    completions: Mutex<Receiver<Completion>>,
    /// Set on drop, so that the loader thread skips the loads it has not started.
    stop: Arc<AtomicBool>,
    loader_thread: Option<JoinHandle<()>>,
}

/// The state of one asset.
enum Entry {
    Loading,
    Loaded(AnyAsset),
    Failed(LoadError),
}

/// A file to load, sent to the loader thread.
struct Request {
    index: u32,
    /// The full path of the file.
    path: PathBuf,
    loader: Arc<dyn ErasedLoader>,
}

/// A load done, sent back by the loader thread.
struct Completion {
    index: u32,
    result: Result<AnyAsset, LoadError>,
}

impl Assets {
    /// Starts the loader thread, which decodes the assets on `jobs`, and registers the
    /// [`ImageLoader`].
    ///
    /// # Errors
    ///
    /// Returns the error of the operating system when the loader thread cannot be started.
    pub fn new(jobs: Arc<JobSystem>, config: AssetConfig) -> io::Result<Self> {
        let (requests, request_receiver) = mpsc::channel();
        let (completion_sender, completions) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let loader_stop = Arc::clone(&stop);
        let loader_thread = thread::Builder::new()
            .name(LOADER_THREAD_NAME.to_owned())
            .spawn(move || {
                run_loader(&jobs, &request_receiver, &completion_sender, &loader_stop);
            })?;
        let mut assets = Self {
            root: config.root,
            loaders: HashMap::new(),
            handles: HashMap::new(),
            entries: Vec::new(),
            paths: Vec::new(),
            requests: Some(requests),
            completions: Mutex::new(completions),
            stop,
            loader_thread: Some(loader_thread),
        };
        assets.register_loader(ImageLoader);
        Ok(assets)
    }

    /// Registers a loader for the extensions it gives.
    ///
    /// It replaces the loader registered before for the same type of asset and the same
    /// extension, if any. It applies to the paths asked for afterwards only: the assets already
    /// asked for keep their state, even those that failed for want of a loader.
    pub fn register_loader<L: AssetLoader>(&mut self, loader: L) {
        let type_id = TypeId::of::<L::Asset>();
        let extensions: Vec<String> = loader
            .extensions()
            .iter()
            .map(|extension| extension.to_ascii_lowercase())
            .collect();
        let loader: Arc<dyn ErasedLoader> = Arc::new(loader);
        for extension in extensions {
            self.loaders
                .insert((type_id, extension), Arc::clone(&loader));
        }
    }

    /// Starts loading the file at `path`, relative to the root folder, as an asset of type `T`,
    /// and returns its handle right away.
    ///
    /// Asking again for the same path as the same type gives the same handle, without loading
    /// the file again. When no loader of `T` is registered for the extension of the file, the
    /// asset fails at once, and the error is logged.
    ///
    /// The path is not checked: an absolute path, or one that goes up with `..`, reaches out of
    /// the root folder.
    ///
    /// # Panics
    ///
    /// Panics if 2³² different assets were already asked for.
    pub fn load<T: Asset>(&mut self, path: impl AsRef<Path>) -> Handle<T> {
        let path = path.as_ref();
        let type_id = TypeId::of::<T>();
        let key = (type_id, path.to_path_buf());
        if let Some(&index) = self.handles.get(&key) {
            return Handle::new(index);
        }
        let index = u32::try_from(self.entries.len()).expect("fewer than 2³² assets");
        let extension = path
            .extension()
            .and_then(OsStr::to_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let loader = self.loaders.get(&(type_id, extension.clone()));
        let entry = if let Some(loader) = loader {
            self.request(index, path, Arc::clone(loader))
        } else {
            let error = LoadError::NoLoader { extension };
            log_failure(path, &error);
            Entry::Failed(error)
        };
        self.entries.push(entry);
        self.paths.push(key.1.clone());
        self.handles.insert(key, index);
        Handle::new(index)
    }

    /// Sends a file to the loader thread, and returns the state of its asset.
    fn request(&self, index: u32, path: &Path, loader: Arc<dyn ErasedLoader>) -> Entry {
        let request = Request {
            index,
            path: self.root.join(path),
            loader,
        };
        let sent = self
            .requests
            .as_ref()
            .is_some_and(|requests| requests.send(request).is_ok());
        if sent {
            Entry::Loading
        } else {
            // The channel is closed only if the loader thread exited, which only a panic does.
            let error = LoadError::Panicked;
            log_failure(path, &error);
            Entry::Failed(error)
        }
    }

    /// Stores the assets loaded since the last call, and logs the loads that failed.
    ///
    /// Called once per frame: until then, the assets loaded meanwhile stay
    /// [`LoadState::Loading`].
    pub fn update(&mut self) {
        fresnel_profile::zone!("assets update");
        let completions = self
            .completions
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        for Completion { index, result } in completions.try_iter() {
            let index = index as usize;
            self.entries[index] = match result {
                Ok(asset) => Entry::Loaded(asset),
                Err(error) => {
                    log_failure(&self.paths[index], &error);
                    Entry::Failed(error)
                }
            };
        }
    }

    /// Where the load of the asset of `handle` stands.
    ///
    /// # Panics
    ///
    /// Panics if `handle` was not made by this `Assets`.
    #[must_use]
    pub fn state<T: Asset>(&self, handle: Handle<T>) -> LoadState {
        match self.entry(handle) {
            Entry::Loading => LoadState::Loading,
            Entry::Loaded(_) => LoadState::Loaded,
            Entry::Failed(_) => LoadState::Failed,
        }
    }

    /// The asset of `handle`, once it is loaded.
    ///
    /// # Panics
    ///
    /// Panics if `handle` was not made by this `Assets`.
    #[must_use]
    pub fn get<T: Asset>(&self, handle: Handle<T>) -> Option<&T> {
        match self.entry(handle) {
            Entry::Loaded(asset) => asset.downcast_ref(),
            Entry::Loading | Entry::Failed(_) => None,
        }
    }

    /// Why the asset of `handle` failed to load, if it did.
    ///
    /// # Panics
    ///
    /// Panics if `handle` was not made by this `Assets`.
    #[must_use]
    pub fn error<T: Asset>(&self, handle: Handle<T>) -> Option<&LoadError> {
        match self.entry(handle) {
            Entry::Failed(error) => Some(error),
            Entry::Loading | Entry::Loaded(_) => None,
        }
    }

    fn entry<T>(&self, handle: Handle<T>) -> &Entry {
        self.entries
            .get(handle.index() as usize)
            .expect("the handle was made by this `Assets`")
    }
}

impl Drop for Assets {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Closing the channel ends the loop of the loader thread.
        self.requests = None;
        if let Some(loader_thread) = self.loader_thread.take() {
            // The loader thread never panics: the panics of the loaders are caught.
            let _ = loader_thread.join();
        }
    }
}

/// The loop of the loader thread: reads the files asked for, then decodes them on the job system.
fn run_loader(
    jobs: &JobSystem,
    requests: &Receiver<Request>,
    completions: &Sender<Completion>,
    stop: &AtomicBool,
) {
    fresnel_profile::set_thread_name(LOADER_THREAD_NAME);
    while let Ok(first) = requests.recv() {
        let mut files = Vec::new();
        for request in iter::once(first).chain(requests.try_iter()) {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            match read(&request.path) {
                Ok(bytes) => files.push((request, bytes)),
                Err(error) => send(completions, request.index, Err(LoadError::Read(error))),
            }
        }
        jobs.scope(|s| {
            for (request, bytes) in files {
                s.spawn(move || {
                    let result = decode(request.loader.as_ref(), &bytes);
                    send(completions, request.index, result);
                });
            }
        });
    }
}

fn read(path: &Path) -> io::Result<Vec<u8>> {
    fresnel_profile::zone!("asset read");
    fs::read(path)
}

/// Runs a loader, turning its panic into an error so that the loader thread goes on.
fn decode(loader: &dyn ErasedLoader, bytes: &[u8]) -> Result<AnyAsset, LoadError> {
    fresnel_profile::zone!("asset decode");
    panic::catch_unwind(AssertUnwindSafe(|| loader.load(bytes))).unwrap_or(Err(LoadError::Panicked))
}

fn send(completions: &Sender<Completion>, index: u32, result: Result<AnyAsset, LoadError>) {
    // The channel is closed only once the `Assets` is dropped, which no longer needs the result.
    let _ = completions.send(Completion { index, result });
}

fn log_failure(path: &Path, error: &LoadError) {
    fresnel_log::error!("the asset `{}` failed to load: {error}", path.display());
}
