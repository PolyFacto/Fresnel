//! Helpers shared by the integration tests: test content in real directories, mounted as layers.

use std::fs;
use std::path::PathBuf;

use fresnel_assets::{VirtualFileSystem, VirtualPath};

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
