//! Helpers shared by the tests. Each test file is a process of its own, because the logs can be
//! initialised only once per process.

use std::path::{Path, PathBuf};
use std::{env, fs, process};

use fresnel_log::{Config, LevelFilter};

/// Name of the game in the tests, and so of the log file.
pub const GAME_NAME: &str = "game";

/// An empty folder for the files of the test `name`.
pub fn empty_directory(name: &str) -> PathBuf {
    let directory = env::temp_dir().join(format!("fresnel_log_{name}_{}", process::id()));
    if directory.exists() {
        fs::remove_dir_all(&directory).expect("the folder of the test should be deleted");
    }
    fs::create_dir_all(&directory).expect("the folder of the test should be created");
    directory
}

/// The settings of the tests: up to `Info`, without the console.
pub fn config(directory: &Path) -> Config {
    Config {
        max_level: LevelFilter::Info,
        console: false,
        ..Config::new(directory, GAME_NAME, "1.2.3")
    }
}

/// The text of the log file of the current run.
pub fn read_log(directory: &Path) -> String {
    fresnel_log::flush();
    fs::read_to_string(directory.join(format!("{GAME_NAME}.log")))
        .expect("the log file should be readable")
}
