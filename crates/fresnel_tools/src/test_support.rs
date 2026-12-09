//! Helpers shared by the tests of several modules.

use std::fs;
use std::path::{Path, PathBuf};

/// A directory of a test's own under the system's temporary directory: emptied when created, removed when
/// dropped.
pub(crate) struct TemporaryDirectory {
    path: PathBuf,
}

impl TemporaryDirectory {
    /// The directory of the test named `test`, in this process.
    pub(crate) fn new(test: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("fresnel_tools_{test}_{}", std::process::id()));
        if path.exists() {
            fs::remove_dir_all(&path).expect("the previous run's directory can be removed");
        }
        fs::create_dir_all(&path).expect("the directory can be created");
        Self { path }
    }

    /// Where it lies.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Writes `bytes` into the file at `relative`, creating its directories.
    pub(crate) fn write(&self, relative: &Path, bytes: &[u8]) {
        let file = self.path.join(relative);
        fs::create_dir_all(file.parent().expect("a file lies in a directory"))
            .expect("the file's directory can be created");
        fs::write(file, bytes).expect("the file can be written");
    }
}

impl Drop for TemporaryDirectory {
    fn drop(&mut self) {
        // A directory left behind only takes room in the temporary directory: never worth failing a test.
        let _ = fs::remove_dir_all(&self.path);
    }
}
