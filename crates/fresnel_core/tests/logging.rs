//! End-to-end test of the process-wide logger: macros, filtering, rate limiting and the file output.
//!
//! The logger is global, so this binary holds a single test to keep it free of races between tests.

mod common;

use std::time::Duration;

use common::TemporaryLogFile;
use fresnel_core::log::{Filter, Level, LevelFilter, LogConfig, STATIC_MAX_LEVEL};

/// Long enough that no repeated message of the test is emitted twice.
const RATE_LIMIT_INTERVAL: Duration = Duration::from_secs(3_600);
/// Calls made to the rate-limited call site.
const RATE_LIMITED_CALLS: usize = 3;

mod verbose {
    pub(crate) fn emit() {
        fresnel_core::trace!("trace from verbose");
    }
}

#[test]
fn global_logger_writes_filtered_records_to_file() {
    fresnel_core::error!("discarded before initialization");

    let log_file = TemporaryLogFile::new("logging_test");
    fresnel_core::log::init(LogConfig {
        filter: Filter::new(LevelFilter::Warn).with_module("logging::verbose", LevelFilter::Trace),
        is_console_enabled: false,
        file: Some(log_file.path()),
    })
    .expect("log file can be created in the temporary directory");

    fresnel_core::info!("below the default level");
    fresnel_core::warn!("visible {}", 1);
    fresnel_core::error!("visible {}", 2);
    verbose::emit();
    for call in 0..RATE_LIMITED_CALLS {
        fresnel_core::log_every!(RATE_LIMIT_INTERVAL, Level::Warn, "repeated {call}");
    }

    let contents = log_file.read_and_remove();

    let lines: Vec<&str> = contents.lines().collect();
    let has_line = |level: &str, module: &str, message: &str| {
        lines
            .iter()
            .any(|line| line.contains(level) && line.ends_with(&format!(" {module}: {message}")))
    };
    assert!(has_line(" WARN ", "logging", "visible 1"), "{contents}");
    assert!(has_line(" ERROR ", "logging", "visible 2"), "{contents}");
    assert!(has_line(" WARN ", "logging", "repeated 0"), "{contents}");
    assert!(!contents.contains("discarded"), "{contents}");
    assert!(!contents.contains("below the default level"), "{contents}");
    assert!(!contents.contains("repeated 1"), "{contents}");

    let is_trace_compiled_in = STATIC_MAX_LEVEL >= LevelFilter::Trace;
    assert_eq!(
        has_line(" TRACE ", "logging::verbose", "trace from verbose"),
        is_trace_compiled_in,
        "{contents}"
    );
    let expected_lines = if is_trace_compiled_in { 4 } else { 3 };
    assert_eq!(lines.len(), expected_lines, "{contents}");
}
