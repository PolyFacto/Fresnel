//! End-to-end test of the panic hook installed by `log::init`: a panic ends up in the log file.
//!
//! The logger and the panic hook are global, so this binary holds a single test.

mod common;

use std::thread;

use common::TemporaryLogFile;
use fresnel_core::log::{Filter, LevelFilter, LogConfig};

/// Name of the thread that panics.
const PANICKING_THREAD: &str = "panicking-worker";
/// Message of the panic.
const PANIC_MESSAGE: &str = "atlas page 3 missing";

#[test]
fn panic_is_written_to_the_log_file_whatever_the_filter() {
    let log_file = TemporaryLogFile::new("panic_logging_test");
    fresnel_core::log::init(LogConfig {
        filter: Filter::new(LevelFilter::Off),
        file: Some(log_file.path()),
        ..LogConfig::default()
    })
    .expect("log file can be created in the temporary directory");

    let worker = thread::Builder::new()
        .name(PANICKING_THREAD.to_owned())
        .spawn(|| panic!("{PANIC_MESSAGE}"))
        .expect("the worker thread can be spawned");
    assert!(worker.join().is_err(), "the worker thread panics");

    let contents = log_file.read_and_remove();
    let panic_line = contents
        .lines()
        .find(|line| line.contains(" ERROR ") && line.ends_with(PANIC_MESSAGE))
        .unwrap_or_else(|| panic!("no panic record in the log:\n{contents}"));
    let expected_context = format!(" [{PANICKING_THREAD}] panic: panicked at {}:", file!());
    assert!(panic_line.contains(&expected_context), "{panic_line}");
    // Release builds capture a backtrace only when `RUST_BACKTRACE` asks for one, which the test does not control.
    if cfg!(debug_assertions) {
        assert!(contents.contains("\nstack backtrace:\n"), "{contents}");
    }
}
