//! Helpers shared by the integration tests.
//!
//! A `mod.rs` file rather than `common.rs`: Cargo builds every `.rs` file directly under `tests/` as a test binary
//! of its own.

use std::fs;
use std::path::PathBuf;

/// A log file path in a directory of its own under the system's temporary directory, one level below it so
/// that the logger has to create the missing directories.
pub(crate) struct TemporaryLogFile {
    directory: PathBuf,
}

impl TemporaryLogFile {
    /// Names the directory after `test_name` and the process id, so concurrent test runs never collide.
    pub(crate) fn new(test_name: &str) -> Self {
        Self {
            directory: std::env::temp_dir()
                .join(format!("fresnel_core_{test_name}_{}", std::process::id())),
        }
    }

    pub(crate) fn path(&self) -> PathBuf {
        self.directory.join("nested").join("session.log")
    }

    /// Reads the log file, then removes its directory.
    pub(crate) fn read_and_remove(self) -> String {
        let contents = fs::read_to_string(self.path()).expect("log file is readable");
        fs::remove_dir_all(&self.directory).expect("temporary log directory can be removed");
        contents
    }
}
