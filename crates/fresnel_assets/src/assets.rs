//! The assets of one type: loaded once per path, in the background, named by handles.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use fresnel_ecs::{Res, ResMut, Resource, World};
use fresnel_jobs::JobSystem;

use crate::load::{LoadRequest, Loaded, spawn_load};
use crate::report::{LoadBatch, report_failure, report_reload_failure};
use crate::{Asset, Handle, LoadState, VirtualFileSystem, VirtualPath};

/// Workers of the job system per asset loading at the same time, for each type of asset: half of them at most
/// read and decode files, so the frame's own work always finds free workers.
const WORKERS_PER_LOAD: usize = 2;

/// The identity the next store of assets gets: each store made in the process has its own.
static NEXT_STORE_ID: AtomicU64 = AtomicU64::new(0);

/// Which [`Assets`] store a handle comes from: each store made has its own, whatever the type of its assets. What
/// keeps copies of a store's assets by handle (textures on the GPU) starts over when the store it reads is
/// another one, such as a world replaced by another (an editor's Play).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StoreId(u64);

/// The assets of type `T`, a resource: each is named by a [`Handle`], loaded from its file in the background,
/// and kept for the whole run.
///
/// [`load`](Self::load) returns at once: the asset is read and decoded on the job system, and becomes
/// [`Ready`](LoadState::Ready) in the first [`update`](Self::update) after that. A path asked for again gives the
/// same handle, so each file is loaded once. An asset that cannot be loaded is [`Failed`](LoadState::Failed),
/// with an error logged, naming its path: the game runs on. Each asset's loading time is logged at the debug
/// level, and each batch of loads (those that ran together) is summed up in one line.
///
/// **Hot reload**: when files of the virtual file system change (in development builds, see `ContentWatcher`),
/// the next [`update`](Self::update) loads their assets again, in the background. Handles stay valid. A ready asset
/// keeps its previous version until the new one is decoded, and keeps it for good if that fails, with an error
/// logged; a failed asset becomes ready once its file loads. [`reloaded`](Self::reloaded) lists the assets whose
/// content was replaced, for what keeps copies of them (textures on the GPU).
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
///     texts.update(&content, &jobs); // once per frame, by `update_assets`, in a game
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
    /// How many of the virtual file system's changes were already seen, and their assets reloaded.
    changes_seen: usize,
    /// How many of the virtual file system's moves were already seen, and their assets given their new paths.
    moves_seen: usize,
    /// The assets whose content was replaced by a reload, in order, repeated each time.
    reloaded: Vec<Handle<T>>,
    /// Cloned into each load, which sends its result back through it.
    sender: Sender<Loaded<T>>,
    /// Behind a mutex only because a receiver is not `Sync`, which resources must be. It is only reached
    /// through `&mut self`, which needs no locking ([`Mutex::get_mut`]).
    receiver: Mutex<Receiver<Loaded<T>>>,
    id: StoreId,
}

/// An asset, or where its loading stands, its file and its latest load.
#[derive(Debug)]
struct Slot<T> {
    state: SlotState<T>,
    /// The path it is loaded from; `None` for an asset made in code.
    path: Option<VirtualPath>,
    /// The [`LoadRequest::version`] of the latest load asked for: the results of earlier ones are dropped.
    version: u32,
}

/// An asset, or where its loading stands.
#[derive(Debug)]
enum SlotState<T> {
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
            changes_seen: 0,
            moves_seen: 0,
            reloaded: Vec::new(),
            sender,
            receiver: Mutex::new(receiver),
            // Only unique: no other memory is ordered by it.
            id: StoreId(NEXT_STORE_ID.fetch_add(1, Ordering::Relaxed)),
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
    ///
    /// The empty path, the root, names no file yet: what a component holds when added in the editor, until its
    /// file is chosen. Its asset is failed at once, quietly, and keeps the empty path, which scene files write
    /// back as it was.
    pub fn load(&mut self, files: &VirtualFileSystem, path: &VirtualPath) -> Handle<T> {
        if let Some(&handle) = self.by_path.get(path) {
            return handle;
        }
        let handle = match (!path.is_root()).then(|| files.open(path)) {
            None => self.push(SlotState::Failed, Some(path.clone())),
            Some(Ok(file)) => {
                let handle = self.push(SlotState::Loading, Some(path.clone()));
                self.waiting.push_back(LoadRequest {
                    index: handle.index(),
                    version: 0,
                    file,
                });
                handle
            }
            Some(Err(error)) => {
                report_failure(path, &error);
                self.push(SlotState::Failed, Some(path.clone()))
            }
        };
        self.by_path.insert(path.clone(), handle);
        handle
    }

    /// This store's identity, which no other store made in the process shares.
    #[must_use]
    pub fn id(&self) -> StoreId {
        self.id
    }

    /// Adds `asset`, made in code rather than loaded: it is ready at once.
    pub fn add(&mut self, asset: T) -> Handle<T> {
        self.push(SlotState::Ready(asset), None)
    }

    /// Where the asset of `handle` stands, or `None` if `handle` comes from another `Assets`.
    #[must_use]
    pub fn state(&self, handle: Handle<T>) -> Option<LoadState> {
        self.slots
            .get(handle.index() as usize)
            .map(|slot| match slot.state {
                SlotState::Loading => LoadState::Loading,
                SlotState::Ready(_) => LoadState::Ready,
                SlotState::Failed => LoadState::Failed,
            })
    }

    /// The asset of `handle` once it is [`Ready`](LoadState::Ready).
    #[must_use]
    pub fn get(&self, handle: Handle<T>) -> Option<&T> {
        match self
            .slots
            .get(handle.index() as usize)
            .map(|slot| &slot.state)
        {
            Some(SlotState::Ready(asset)) => Some(asset),
            _ => None,
        }
    }

    /// The path the asset of `handle` is loaded from, or `None` if it was made in code or `handle` comes from
    /// another `Assets`. For assets whose content names other files beside it, such as the atlas pages of a
    /// packed sprite.
    #[must_use]
    pub fn path(&self, handle: Handle<T>) -> Option<&VirtualPath> {
        self.slots.get(handle.index() as usize)?.path.as_ref()
    }

    /// The handle of the asset of `path`, if it was [loaded](Self::load).
    #[must_use]
    pub fn find(&self, path: &VirtualPath) -> Option<Handle<T>> {
        self.by_path.get(path).copied()
    }

    /// Every handle given so far, in the order they were given.
    pub fn handles(&self) -> impl Iterator<Item = Handle<T>> + use<T> {
        (0..self.slots.len() as u32).map(Handle::from_index)
    }

    /// Loads asked for and not collected yet by an [`update`](Self::update), waiting or running, reloads
    /// included: once it is zero, every asset asked for is ready or failed.
    #[must_use]
    pub fn pending(&self) -> usize {
        self.waiting.len() + self.in_flight
    }

    /// Every asset whose content a reload replaced, in the order they were replaced, repeated each time: those
    /// ready with a previous version, and those failed before. Grows only with hot reload.
    ///
    /// What keeps copies of assets (textures on the GPU) keeps how many entries it has seen, and copies again
    /// the assets of those after.
    #[must_use]
    pub fn reloaded(&self) -> &[Handle<T>] {
        &self.reloaded
    }

    /// Collects the loads finished in the background, making their assets ready or failed; gives the assets whose
    /// file moved in `files` since the previous update their new paths, under the same handles, and reloads the
    /// assets whose file changed; and starts waiting loads on `jobs`. Called once per frame by [`update_assets`].
    ///
    /// For each type of asset, at most one load per two workers runs at a time; the others wait their turn, so
    /// that loading never takes every worker from the frame's work.
    pub fn update(&mut self, files: &VirtualFileSystem, jobs: &JobSystem) {
        self.collect_finished();
        self.follow_moves(files);
        self.reload_changed(files);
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
            let slot = &mut self.slots[request.index as usize];
            if request.version != slot.version {
                // A later load of the asset replaces this one.
                continue;
            }
            match result {
                Ok(asset) => {
                    self.batch.loaded(&request, started_at);
                    if !matches!(slot.state, SlotState::Loading) {
                        self.reloaded.push(Handle::from_index(request.index));
                    }
                    slot.state = SlotState::Ready(asset);
                }
                Err(failure) => {
                    self.batch.failed(&request, &failure);
                    if !matches!(slot.state, SlotState::Ready(_)) {
                        slot.state = SlotState::Failed;
                    }
                }
            }
        }
    }

    /// Gives the assets loaded from inside the entries moved in `files` since the previous call their new paths,
    /// under the same handles: what names them by handle (a scene's entities) names the new paths when saved. An
    /// asset already loaded from the new path keeps its handle, but the path names the moved one from then on.
    fn follow_moves(&mut self, files: &VirtualFileSystem) {
        let moves = files.moves();
        let unseen = moves.get(self.moves_seen..).unwrap_or_default();
        self.moves_seen = moves.len();
        for (from, to) in unseen {
            let moved: Vec<(VirtualPath, VirtualPath, Handle<T>)> = self
                .by_path
                .iter()
                .filter_map(|(path, &handle)| Some((path.clone(), path.moved(from, to)?, handle)))
                .collect();
            for (old, new, handle) in moved {
                self.by_path.remove(&old);
                self.slots[handle.index() as usize].path = Some(new.clone());
                self.by_path.insert(new, handle);
            }
        }
    }

    /// Asks to load again the assets whose file changed in `files` since the previous call.
    fn reload_changed(&mut self, files: &VirtualFileSystem) {
        let changes = files.changes();
        let unseen = changes.get(self.changes_seen..).unwrap_or_default();
        self.changes_seen = changes.len();
        for path in unseen {
            let Some(&handle) = self.by_path.get(path) else {
                continue;
            };
            match files.open(path) {
                Ok(file) => {
                    let slot = &mut self.slots[handle.index() as usize];
                    slot.version += 1;
                    self.waiting.push_back(LoadRequest {
                        index: handle.index(),
                        version: slot.version,
                        file,
                    });
                }
                Err(error) => report_reload_failure(path, &error),
            }
        }
    }

    /// Adds an asset in `state`, loaded from `path`, and returns its handle.
    fn push(&mut self, state: SlotState<T>, path: Option<VirtualPath>) -> Handle<T> {
        let index = u32::try_from(self.slots.len()).expect("fewer than 2^32 assets of a type");
        self.slots.push(Slot {
            state,
            path,
            version: 0,
        });
        Handle::from_index(index)
    }
}

/// Loads the asset of `path` into `world`'s [`Assets<T>`] (added if it lacks them), from its
/// [`VirtualFileSystem`]: its handle, or `None` if the world has no file system. A path loaded before gives its
/// handle at once, without changing the world.
pub fn load_asset<T: Asset>(world: &mut World, path: &VirtualPath) -> Option<Handle<T>> {
    if let Some(handle) = world
        .resource::<Assets<T>>()
        .and_then(|assets| assets.find(path))
    {
        return Some(handle);
    }
    world.resource::<VirtualFileSystem>()?;
    let mut assets = world.remove_resource::<Assets<T>>().unwrap_or_default();
    let handle = world
        .resource::<VirtualFileSystem>()
        .map(|files| assets.load(files, path));
    world.insert_resource(assets);
    handle
}

/// System updating the [`Assets<T>`] resource once per frame: collects the loads finished in the background,
/// reloads the assets whose file changed in the [`VirtualFileSystem`] resource, and starts waiting loads (see
/// [`Assets::update`]).
pub fn update_assets<T: Asset>(
    mut assets: ResMut<Assets<T>>,
    files: Res<VirtualFileSystem>,
    jobs: &JobSystem,
) {
    assets.update(&files, jobs);
}
