//! Helpers shared by the integration tests: test content in real directories, mounted as layers, and a test asset.

use std::fmt;
use std::fs;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::thread;

use fresnel_assets::{Asset, Assets, Handle, LoadState, VirtualFileSystem, VirtualPath};
use fresnel_jobs::JobSystem;

/// A directory of test content, emptied when created, under Cargo's temporary directory for integration tests.
pub(crate) struct Content {
    pub(crate) root: PathBuf,
}

impl Content {
    /// The directory `layer` of the test `test`, each test using its own name so tests can run in parallel.
    pub(crate) fn new(test: &str, layer: &str) -> Self {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(test)
            .join(layer);
        if root.exists() {
            fs::remove_dir_all(&root).expect("the previous run's content can be removed");
        }
        fs::create_dir_all(&root).expect("the content directory can be created");
        Self { root }
    }

    /// Writes `contents` to the file at `path`, `/`-separated, creating its directories.
    pub(crate) fn file(&self, path: &str, contents: &str) -> &Self {
        let physical = self.root.join(path);
        let parent = physical.parent().expect("a file lies in a directory");
        fs::create_dir_all(parent).expect("the file's directories can be created");
        fs::write(physical, contents).expect("the file can be written");
        self
    }

    /// Creates the directory at `path`, `/`-separated.
    pub(crate) fn directory(&self, path: &str) -> &Self {
        fs::create_dir_all(self.root.join(path)).expect("the directory can be created");
        self
    }
}

pub(crate) fn path(text: &str) -> VirtualPath {
    VirtualPath::new(text).expect("test paths are valid")
}

/// Mounts each content directory as a layer, in order.
pub(crate) fn mount(layers: &[&Content]) -> VirtualFileSystem {
    let mut file_system = VirtualFileSystem::new();
    for (position, content) in layers.iter().enumerate() {
        file_system
            .mount_directory(format!("layer {position}"), &content.root)
            .expect("test content can be mounted");
    }
    file_system
}

/// Content of a file whose decoder panics.
pub(crate) const PANIC: &str = "panic";

/// A test asset: a file holding a number, as text.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Number(pub(crate) u32);

#[derive(Debug)]
pub(crate) struct NotANumber;

impl fmt::Display for NotANumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "not a number")
    }
}

impl std::error::Error for NotANumber {}

impl Asset for Number {
    type Error = NotANumber;

    fn decode(bytes: &[u8]) -> Result<Self, Self::Error> {
        let text = std::str::from_utf8(bytes).map_err(|_| NotANumber)?;
        assert_ne!(text, PANIC, "the test asks the decoder to panic");
        text.parse().map(Number).map_err(|_| NotANumber)
    }
}

/// A pool of `worker_count` workers.
pub(crate) fn pool(worker_count: usize) -> JobSystem {
    let worker_count = NonZeroUsize::new(worker_count).expect("tests ask for at least one worker");
    JobSystem::with_worker_count(worker_count).expect("the test machine can create threads")
}

/// Updates `assets` as frames would, until `handle` is no longer loading; returns its state.
pub(crate) fn settle(
    assets: &mut Assets<Number>,
    files: &VirtualFileSystem,
    jobs: &JobSystem,
    handle: Handle<Number>,
) -> LoadState {
    loop {
        assets.update(files, jobs);
        match assets.state(handle) {
            Some(LoadState::Loading) => thread::yield_now(),
            Some(state) => return state,
            None => panic!("{handle:?} comes from these assets"),
        }
    }
}
