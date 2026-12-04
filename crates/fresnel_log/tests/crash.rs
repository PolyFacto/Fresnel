//! Writing a crash report when a thread panics.

mod common;

use std::{fs, thread};

#[test]
fn writes_a_crash_report_when_a_thread_panics() {
    let directory = common::empty_directory("crash");
    fresnel_log::init(common::config(&directory)).expect("the logs should start");
    fresnel_log::info!("before the crash");

    let worker = thread::Builder::new()
        .name("worker".to_owned())
        .spawn(|| panic!("the worker failed"))
        .expect("the thread should start");
    assert!(worker.join().is_err());

    let reports: Vec<_> = fs::read_dir(directory.join("crashes"))
        .expect("the crash folder should exist")
        .map(|entry| entry.expect("the entry should be readable").path())
        .collect();
    assert_eq!(reports.len(), 1, "{reports:?}");
    let report = fs::read_to_string(&reports[0]).expect("the report should be readable");
    assert!(report.contains("Game:     game 1.2.3"), "{report}");
    assert!(report.contains("Thread:   worker"), "{report}");
    assert!(report.contains("Panic:    the worker failed"), "{report}");
    assert!(report.contains("Location: crates"), "{report}");
    assert!(report.contains("Backtrace:"), "{report}");
    assert!(report.contains("before the crash"), "{report}");
    assert!(report.contains("thread 'worker' panicked"), "{report}");

    let log = common::read_log(&directory);
    assert!(log.contains("crash report written to"), "{log}");
}
