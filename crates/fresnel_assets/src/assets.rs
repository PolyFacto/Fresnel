//! The asset manager: loads assets in the background, and keeps them for their handles.
//!
//! A thread of its own, the loader thread, reads the files: reading blocks, and a job must not
//! block. It reads every file asked for since its last batch, then decodes them in parallel, one
//! job per file, in a scope of the job system. The decoded assets go back to the [`Assets`]
//! through a channel, and [`Assets::update`] stores them, so that reading an asset takes no lock.
//!
//! With the `hot_reload` feature, [`Assets::update`] also sends the assets whose file changed to
//! the loader thread, which loads them again the same way.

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

use fresnel_ecs::Resource;
use fresnel_jobs::JobSystem;

use crate::depth_map::DepthMapLoader;
use crate::handle::Handle;
#[cfg(feature = "hot_reload")]
use crate::hot_reload::HotReload;
use crate::image::ImageLoader;
use crate::loader::{AnyAsset, Asset, AssetLoader, ErasedLoader, LoadError};
use crate::serialise::{ReadScope, WriteScope};

/// Name of the loader thread, in Tracy and in the panic messages.
const LOADER_THREAD_NAME: &str = "assets";

/// The settings of an [`Assets`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetConfig {
    /// The folder the paths given to [`Assets::load`] are relative to.
    pub root: PathBuf,
    /// Whether an asset is loaded again when its file changes. It has an effect only with the
    /// `hot_reload` feature, which shipped builds leave off.
    pub hot_reload: bool,
}

impl AssetConfig {
    /// Settings with the given root folder, and the hot reload on.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            hot_reload: true,
        }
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
/// of the file. [`Assets::new`] registers the [`ImageLoader`] of PNG images and the
/// [`DepthMapLoader`] of 16-bit grey PNG depth maps; other crates
/// register their own with [`Assets::register_loader`].
///
/// With the `hot_reload` feature and [`AssetConfig::hot_reload`], an asset whose file changes is
/// loaded again, and [`Assets::reloaded`] lists it after the next [`Assets::update`].
///
/// It is a [`Resource`]: the engine keeps it in the world, so that the systems read assets with
/// `Res<Assets>` and load them with `ResMut<Assets>`. Snapshots leave it out.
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
    /// The indices of the assets loaded again by the last call to `update`.
    reloaded: Vec<u32>,
    /// `None` when the hot reload is off, or could not start.
    #[cfg(feature = "hot_reload")]
    hot_reload: Option<HotReload>,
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
    /// Whether the file changed after it was asked for, and is loaded again.
    reload: bool,
}

/// A load done, sent back by the loader thread.
struct Completion {
    index: u32,
    reload: bool,
    result: Result<AnyAsset, LoadError>,
}

impl Assets {
    /// Starts the loader thread, which decodes the assets on `jobs`, and registers the
    /// [`ImageLoader`] and the [`DepthMapLoader`].
    ///
    /// With the `hot_reload` feature and [`AssetConfig::hot_reload`], it also starts watching the
    /// root folder. If it cannot, such as when the root folder does not exist, the error is
    /// logged and the hot reload stays off.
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
            reloaded: Vec::new(),
            #[cfg(feature = "hot_reload")]
            hot_reload: None,
        };
        #[cfg(feature = "hot_reload")]
        if config.hot_reload {
            assets.hot_reload = match HotReload::new(&assets.root) {
                Ok(hot_reload) => Some(hot_reload),
                Err(error) => {
                    fresnel_log::error!(
                        "the hot reload of the assets is off: `{}` cannot be watched: {error}",
                        assets.root.display()
                    );
                    None
                }
            };
        }
        assets.register_loader(ImageLoader);
        assets.register_loader(DepthMapLoader);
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
        let key = (TypeId::of::<T>(), path.to_path_buf());
        if let Some(&index) = self.handles.get(&key) {
            return Handle::new(index);
        }
        let index = self.next_index();
        self.start(key.0, key.1.clone());
        self.handles.insert(key, index);
        Handle::new(index)
    }

    /// The index the next asset asked for gets.
    ///
    /// # Panics
    ///
    /// Panics if 2³² different assets were already asked for.
    fn next_index(&self) -> u32 {
        u32::try_from(self.entries.len()).expect("fewer than 2³² assets")
    }

    /// Starts loading the file at `path` as a new asset of the type `type_id`, at the next index.
    fn start(&mut self, type_id: TypeId, path: PathBuf) {
        let index = self.next_index();
        let extension = path
            .extension()
            .and_then(OsStr::to_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let loader = self.loaders.get(&(type_id, extension.clone())).cloned();
        #[cfg(feature = "hot_reload")]
        if let Some(hot_reload) = &mut self.hot_reload {
            hot_reload.add(index, &path, loader.clone());
        }
        let entry = if let Some(loader) = loader {
            self.request(index, &path, loader, false)
        } else {
            let error = LoadError::NoLoader { extension };
            log_failure(&path, &error);
            Entry::Failed(error)
        };
        self.entries.push(entry);
        self.paths.push(path);
    }

    /// Sends a file to the loader thread, and returns the state of its asset.
    fn request(
        &self,
        index: u32,
        path: &Path,
        loader: Arc<dyn ErasedLoader>,
        reload: bool,
    ) -> Entry {
        let request = Request {
            index,
            path: self.root.join(path),
            loader,
            reload,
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
    /// [`LoadState::Loading`]. With the hot reload on, it also starts loading again the assets
    /// whose file changed, and [`Assets::reloaded`] gives those loaded again since the last call.
    pub fn update(&mut self) {
        fresnel_profile::zone!("assets update");
        self.reloaded.clear();
        let completions = self
            .completions
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        for Completion {
            index,
            reload,
            result,
        } in completions.try_iter()
        {
            let entry = &mut self.entries[index as usize];
            let path = &self.paths[index as usize];
            match result {
                Ok(asset) => {
                    *entry = Entry::Loaded(asset);
                    if reload && !self.reloaded.contains(&index) {
                        self.reloaded.push(index);
                    }
                }
                // A file that fails to load again keeps its previous version.
                Err(error) if reload && matches!(entry, Entry::Loaded(_)) => {
                    fresnel_log::error!(
                        "the asset `{}` failed to reload and keeps its previous version: {error}",
                        path.display()
                    );
                }
                Err(error) => {
                    log_failure(path, &error);
                    *entry = Entry::Failed(error);
                }
            }
        }
        #[cfg(feature = "hot_reload")]
        self.request_reloads();
    }

    /// Sends the assets whose file changed to the loader thread, to load them again.
    #[cfg(feature = "hot_reload")]
    fn request_reloads(&mut self) {
        let Some(hot_reload) = &mut self.hot_reload else {
            return;
        };
        for (index, loader) in hot_reload.changed() {
            // When the loader thread is gone, `request` logs it, and the asset keeps its state.
            let _ = self.request(index, &self.paths[index as usize], loader, true);
        }
    }

    /// Whether the assets are loaded again when their file changes: the `hot_reload` feature is
    /// on, [`AssetConfig::hot_reload`] too, and the root folder is watched.
    #[must_use]
    pub fn hot_reload(&self) -> bool {
        #[cfg(feature = "hot_reload")]
        return self.hot_reload.is_some();
        #[cfg(not(feature = "hot_reload"))]
        false
    }

    /// The handles of the assets of type `T` that the last call to [`Assets::update`] stored
    /// loaded again, after their file changed.
    ///
    /// The crates that keep a copy of an asset, such as a texture sent to the graphics card,
    /// read it once per frame, after `update`, to update their copy. An asset that had failed to
    /// load and loads once its file is fixed is listed too. Without the hot reload, it is always
    /// empty.
    pub fn reloaded<T: Asset>(&self) -> impl Iterator<Item = Handle<T>> + '_ {
        self.reloaded
            .iter()
            .filter(|&&index| {
                matches!(&self.entries[index as usize], Entry::Loaded(asset) if asset.is::<T>())
            })
            .map(|&index| Handle::new(index))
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

    /// The path of the asset of `handle`, relative to the root folder, as it was given to
    /// [`load`](Self::load).
    ///
    /// # Panics
    ///
    /// Panics if `handle` was not made by this `Assets`.
    #[must_use]
    pub fn path<T: Asset>(&self, handle: Handle<T>) -> &Path {
        self.paths
            .get(handle.index() as usize)
            .expect("the handle was made by this `Assets`")
    }

    /// Runs `write`, in which each [`Handle`] made by this `Assets` that a format of the ECS writes
    /// is written as the path of its asset, relative to the root folder.
    ///
    /// A handle is an index, only meaningful for the `Assets` that made it: a component or a
    /// resource that holds one is written to a format of the ECS within `writing`, which the
    /// scenes do when they save a world.
    ///
    /// ```no_run
    /// # use fresnel_assets::Assets;
    /// # use fresnel_ecs::World;
    /// # fn save(assets: &Assets, world: &World) {
    /// let text = assets.writing(|| world.to_text());
    /// # }
    /// ```
    ///
    /// # Panics
    ///
    /// Panics if an `Assets` is already writing or reading its handles on the current thread.
    pub fn writing<R>(&self, write: impl FnOnce() -> R) -> R {
        let _scope = WriteScope::new(&self.paths);
        write()
    }

    /// Runs `read`, in which each [`Handle`] that a format of the ECS reads is read from the path
    /// of its asset, and loaded through this `Assets`, as [`load`](Self::load) does.
    ///
    /// The assets read are loaded even if the read fails afterwards. The scenes read their files
    /// within `reading`.
    ///
    /// ```no_run
    /// # use fresnel_assets::Assets;
    /// # use fresnel_ecs::{TypeRegistry, World};
    /// # fn spawn(assets: &mut Assets, world: &mut World, text: &str, types: &TypeRegistry) {
    /// let entities = assets.reading(|| world.read_text(text, types));
    /// # }
    /// ```
    ///
    /// # Panics
    ///
    /// Panics if an `Assets` is already writing or reading its handles on the current thread, or
    /// if 2³² different assets were already asked for.
    pub fn reading<R>(&mut self, read: impl FnOnce() -> R) -> R {
        let first = self.next_index();
        let scope = Reading {
            scope: ReadScope::new(&mut self.handles, first),
            assets: self,
        };
        let result = read();
        drop(scope);
        result
    }

    fn entry<T>(&self, handle: Handle<T>) -> &Entry {
        self.entries
            .get(handle.index() as usize)
            .expect("the handle was made by this `Assets`")
    }
}

impl Resource for Assets {}

/// Gives an `Assets` back its handles when it stops reading them, even if the read panics, and
/// starts loading the assets asked for meanwhile.
struct Reading<'a> {
    scope: ReadScope,
    assets: &'a mut Assets,
}

impl Drop for Reading<'_> {
    fn drop(&mut self) {
        let (handles, asked) = self.scope.leave();
        self.assets.handles = handles;
        for (type_id, path) in asked {
            self.assets.start(type_id, path);
        }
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
        // An asset asked for twice in a batch, such as one whose file changed while it was
        // loading, is read once. It is a reload only if each request was one, so that the first
        // load of an asset is never listed as a reload.
        let mut batch: HashMap<u32, Request> = HashMap::new();
        for request in iter::once(first).chain(requests.try_iter()) {
            let reload = request.reload;
            let merged = batch.entry(request.index).or_insert(request);
            merged.reload &= reload;
        }
        let mut files = Vec::new();
        for request in batch.into_values() {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            match read(&request.path) {
                Ok(bytes) => files.push((request, bytes)),
                Err(error) => send(completions, &request, Err(LoadError::Read(error))),
            }
        }
        jobs.scope(|s| {
            for (request, bytes) in files {
                s.spawn(move || {
                    let result = decode(request.loader.as_ref(), &bytes);
                    send(completions, &request, result);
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

fn send(completions: &Sender<Completion>, request: &Request, result: Result<AnyAsset, LoadError>) {
    // The channel is closed only once the `Assets` is dropped, which no longer needs the result.
    let _ = completions.send(Completion {
        index: request.index,
        reload: request.reload,
        result,
    });
}

fn log_failure(path: &Path, error: &LoadError) {
    fresnel_log::error!("the asset `{}` failed to load: {error}", path.display());
}
