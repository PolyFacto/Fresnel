//! The assets of one type: loaded once per path, in the background, named by handles.

use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use fresnel_ecs::{ResMut, Resource};
use fresnel_jobs::JobSystem;

use crate::load::{LoadRequest, Loaded, spawn_load};
use crate::report::{LoadBatch, report_failure};
use crate::{Asset, Handle, LoadState, VirtualFileSystem, VirtualPath};

/// Workers of the job system per asset loading at the same time, for each type of asset: half of them at most
/// read and decode files, so the frame's own work always finds free workers.
const WORKERS_PER_LOAD: usize = 2;

/// The assets of type `T`, a resource: each is named by a [`Handle`], loaded from its file in the background,
/// and kept for the whole run.
///
/// [`load`](Self::load) returns at once: the asset is read and decoded on the job system, and becomes
/// [`Ready`](LoadState::Ready) in the first [`update`](Self::update) after that. A path asked for again gives the
/// same handle, so each file is loaded once. An asset that cannot be loaded is [`Failed`](LoadState::Failed),
/// with an error logged, naming its path: the game runs on. Each asset's loading time is logged at the debug
/// level, and each batch of loads (those that ran together) is summed up in one line.
///
/// ```no_run
/// use fresnel_assets::{Asset, Assets, LoadState, VirtualFileSystem, VirtualPath};
///
/// # struct Text(String);
/// # impl Asset for Text {
/// #     type Error = std::str::Utf8Error;
/// #     fn decode(bytes: &[u8]) -> Result<Self, Self::Error> {
/// #         Ok(Self(std::str::from_utf8(bytes)?.to_owned()))
/// #     }
/// # }
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let jobs = fresnel_jobs::JobSystem::new()?;
/// let mut content = VirtualFileSystem::new();
/// content.mount_directory("base", "content")?;
///
/// let mut texts = Assets::<Text>::new();
/// let intro = texts.load(&content, &VirtualPath::new("texts/intro.txt")?);
/// while texts.state(intro) == Some(LoadState::Loading) {
///     texts.update(&jobs); // once per frame, by `update_assets`, in a game
/// }
/// if let Some(Text(intro)) = texts.get(intro) {
///     fresnel_core::info!("{intro}");
/// }
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
pub struct Assets<T: Asset> {
    /// By handle index.
    slots: Vec<Slot<T>>,
    /// The handle of each path asked for, so that a path is loaded once.
    by_path: HashMap<VirtualPath, Handle<T>>,
    /// Loads not started yet, in the order they were asked for.
    waiting: VecDeque<LoadRequest>,
    /// Loads started and not collected yet.
    in_flight: usize,
    /// The loads running together, summed up when none is left.
    batch: LoadBatch,
    /// Cloned into each load, which sends its result back through it.
    sender: Sender<Loaded<T>>,
    /// Behind a mutex only because a receiver is not `Sync`, which resources must be. It is only reached
    /// through `&mut self`, which needs no locking ([`Mutex::get_mut`]).
    receiver: Mutex<Receiver<Loaded<T>>>,
}

/// An asset, or where its loading stands.
#[derive(Debug)]
enum Slot<T> {
    Loading,
    Ready(T),
    Failed,
}

impl<T: Asset> Resource for Assets<T> {}

impl<T: Asset> Default for Assets<T> {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            slots: Vec::new(),
            by_path: HashMap::new(),
            waiting: VecDeque::new(),
            in_flight: 0,
            batch: LoadBatch::default(),
            sender,
            receiver: Mutex::new(receiver),
        }
    }
}

impl<T: Asset> Assets<T> {
    /// No asset.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The handle of the asset in the file at `path` of `files`, which starts loading in the background at the
    /// next [`update`](Self::update). Returns at once, and never fails: an asset that cannot be loaded is
    /// [`Failed`](LoadState::Failed), with an error logged.
    ///
    /// A path asked for again gives the same handle, whatever its state: a file is loaded once, and an asset
    /// that failed stays failed.
    pub fn load(&mut self, files: &VirtualFileSystem, path: &VirtualPath) -> Handle<T> {
        if let Some(&handle) = self.by_path.get(path) {
            return handle;
        }
        let handle = match files.open(path) {
            Ok(file) => {
                let handle = self.push(Slot::Loading);
                self.waiting.push_back(LoadRequest {
                    index: handle.index(),
                    file,
                });
                handle
            }
            Err(error) => {
                report_failure(path, &error);
                self.push(Slot::Failed)
            }
        };
        self.by_path.insert(path.clone(), handle);
        handle
    }

    /// Adds `asset`, made in code rather than loaded: it is ready at once.
    pub fn add(&mut self, asset: T) -> Handle<T> {
        self.push(Slot::Ready(asset))
    }

    /// Where the asset of `handle` stands, or `None` if `handle` comes from another `Assets`.
    #[must_use]
    pub fn state(&self, handle: Handle<T>) -> Option<LoadState> {
        self.slots
            .get(handle.index() as usize)
            .map(|slot| match slot {
                Slot::Loading => LoadState::Loading,
                Slot::Ready(_) => LoadState::Ready,
                Slot::Failed => LoadState::Failed,
            })
    }

    /// The asset of `handle` once it is [`Ready`](LoadState::Ready).
    #[must_use]
    pub fn get(&self, handle: Handle<T>) -> Option<&T> {
        match self.slots.get(handle.index() as usize) {
            Some(Slot::Ready(asset)) => Some(asset),
            _ => None,
        }
    }

    /// Every handle given so far, in the order they were given.
    pub fn handles(&self) -> impl Iterator<Item = Handle<T>> + use<T> {
        (0..self.slots.len() as u32).map(Handle::from_index)
    }

    /// Collects the loads finished in the background, making their assets ready or failed, and starts waiting
    /// loads on `jobs`. Called once per frame by [`update_assets`].
    ///
    /// For each type of asset, at most one load per two workers runs at a time; the others wait their turn, so
    /// that loading never takes every worker from the frame's work.
    pub fn update(&mut self, jobs: &JobSystem) {
        self.collect_finished();
        let max_in_flight = (jobs.worker_count() / WORKERS_PER_LOAD).max(1);
        while self.in_flight < max_in_flight {
            let Some(request) = self.waiting.pop_front() else {
                break;
            };
            let started_at = Instant::now();
            self.batch.start(started_at);
            spawn_load(jobs, request, started_at, self.sender.clone());
            self.in_flight += 1;
        }
        if self.in_flight == 0 {
            self.batch.finish::<T>();
        }
    }

    /// Stores the loads finished in the background into their slots.
    fn collect_finished(&mut self) {
        let receiver = self
            .receiver
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        while let Ok(loaded) = receiver.try_recv() {
            let Loaded {
                request,
                started_at,
                result,
            } = loaded;
            self.in_flight -= 1;
            let path = request.file.path();
            self.slots[request.index as usize] = match result {
                Ok(asset) => {
                    self.batch.loaded(path, started_at);
                    Slot::Ready(asset)
                }
                Err(failure) => {
                    self.batch.failed(path, &failure);
                    Slot::Failed
                }
            };
        }
    }

    /// Adds `slot` and returns its handle.
    fn push(&mut self, slot: Slot<T>) -> Handle<T> {
        let index = u32::try_from(self.slots.len()).expect("fewer than 2^32 assets of a type");
        self.slots.push(slot);
        Handle::from_index(index)
    }
}

/// System updating the [`Assets<T>`] resource once per frame: collects the loads finished in the background,
/// and starts waiting ones (see [`Assets::update`]).
pub fn update_assets<T: Asset>(mut assets: ResMut<Assets<T>>, jobs: &JobSystem) {
    assets.update(jobs);
}
