//! The hot reload: watches the files of the root folder, and finds the assets to load again when
//! one of them changes.
//!
//! A watcher of the operating system, through `notify`, reports the changes on a thread of its
//! own. They are debounced, since editors often write a file in several steps, and sent through a
//! channel that [`HotReload::changed`] drains once per frame.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use notify_debouncer_full::notify::{EventKind, RecommendedWatcher, RecursiveMode};
use notify_debouncer_full::{DebounceEventResult, Debouncer, RecommendedCache};

use crate::loader::ErasedLoader;

/// How long a file must stay unchanged before its assets are loaded again, so that a file written
/// in several steps is read once it is whole.
const DEBOUNCE_TIMEOUT: Duration = Duration::from_millis(300);

/// Watches the root folder, and keeps what is needed to load each asset again.
pub(crate) struct HotReload {
    /// The root folder, canonical, as the watcher reports the paths.
    root: PathBuf,
    /// In a mutex only so that `Assets` is `Sync`: it is read through `&mut self`, without
    /// locking.
    watcher: Mutex<Watcher>,
    /// The assets of each file, by path relative to the root folder, normalised.
    files: HashMap<PathBuf, Vec<u32>>,
    /// The loader of each asset, by index, or `None` for an asset that has no loader.
    loaders: Vec<Option<Arc<dyn ErasedLoader>>>,
}

/// The watcher of the operating system, and the changes it reports.
struct Watcher {
    /// Stops watching when dropped.
    _debouncer: Debouncer<RecommendedWatcher, RecommendedCache>,
    events: Receiver<DebounceEventResult>,
}

impl HotReload {
    /// Starts watching the files of `root` and of its subfolders.
    ///
    /// # Errors
    ///
    /// Returns an error when the root folder does not exist, or when the operating system cannot
    /// watch it.
    pub(crate) fn new(root: &Path) -> io::Result<Self> {
        let root = fs::canonicalize(root)?;
        let (sender, events) = mpsc::channel();
        let mut debouncer = notify_debouncer_full::new_debouncer(DEBOUNCE_TIMEOUT, None, sender)
            .map_err(io::Error::other)?;
        debouncer
            .watch(&root, RecursiveMode::Recursive)
            .map_err(io::Error::other)?;
        Ok(Self {
            root,
            watcher: Mutex::new(Watcher {
                _debouncer: debouncer,
                events,
            }),
            files: HashMap::new(),
            loaders: Vec::new(),
        })
    }

    /// Records a new asset: the file at `path`, relative to the root folder, read by `loader`.
    ///
    /// The assets are added in the order of their indices.
    pub(crate) fn add(&mut self, index: u32, path: &Path, loader: Option<Arc<dyn ErasedLoader>>) {
        debug_assert_eq!(
            index as usize,
            self.loaders.len(),
            "assets are added in order"
        );
        self.files.entry(normalise(path)).or_default().push(index);
        self.loaders.push(loader);
    }

    /// The assets whose file changed since the last call, with their loaders.
    ///
    /// When the operating system dropped changes, such as after many files changed at once, every
    /// asset is loaded again, since there is no telling which changed.
    pub(crate) fn changed(&mut self) -> Vec<(u32, Arc<dyn ErasedLoader>)> {
        let watcher = self
            .watcher
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        let mut changed_files = HashSet::new();
        let mut rescan = false;
        for result in watcher.events.try_iter() {
            match result {
                Ok(events) => {
                    rescan |= events.iter().any(|event| event.need_rescan());
                    let paths = events
                        .iter()
                        .filter(|event| !matches!(event.kind, EventKind::Access(_)))
                        .flat_map(|event| &event.paths)
                        .filter_map(|path| path.strip_prefix(&self.root).ok())
                        .map(normalise);
                    changed_files.extend(paths);
                }
                Err(errors) => {
                    for error in errors {
                        fresnel_log::warn!("the hot reload of the assets missed a change: {error}");
                    }
                }
            }
        }
        let indices: Vec<u32> = if rescan {
            fresnel_log::warn!("the hot reload dropped changes of files: every asset reloads");
            (0..).take(self.loaders.len()).collect()
        } else {
            changed_files
                .iter()
                .filter_map(|file| self.files.get(file))
                .flatten()
                .copied()
                .collect()
        };
        indices
            .into_iter()
            .filter_map(|index| {
                let loader = self.loaders[index as usize].as_ref()?;
                Some((index, Arc::clone(loader)))
            })
            .collect()
    }
}

/// The path as the watcher reports it: without `.` components, with the separator of the
/// platform.
fn normalise(path: &Path) -> PathBuf {
    path.components()
        .filter(|component| *component != Component::CurDir)
        .collect()
}
