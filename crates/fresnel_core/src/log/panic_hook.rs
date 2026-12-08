//! Writes panics to the log, so that a log file sent with a bug report contains the crash.
//!
//! The hook writes one `ERROR` record, whatever the filter, from the panicking thread:
//!
//! ```text
//! 2026-12-08T10:15:32.123Z ERROR [worker] panic: panicked at src/ecs/query.rs:42:9: index out of bounds
//! ```
//!
//! then hands the panic to the previously installed hook, which by default prints it to standard error.

use std::backtrace::{Backtrace, BacktraceStatus};
use std::fmt;
use std::panic::{self, PanicHookInfo};
use std::sync::Once;

use super::dispatch::dispatch_unfiltered;
use super::level::Level;

/// Written in the module column of panic records, in place of a module path.
const PANIC_MODULE: &str = "panic";
/// Written in place of the message when the panic payload is not a string, as the default hook does.
const NON_STRING_PAYLOAD: &str = "Box<dyn Any>";
/// Symbol of the standard library frame that calls into the panic machinery: it and the frames above it, down
/// to the panic hook, are left out of logged backtraces.
const PANIC_MACHINERY_FRAME: &str = "__rust_end_short_backtrace";
/// Symbol of the standard library frame that starts the code of a thread: it and the frames below it are left
/// out of logged backtraces.
const THREAD_START_FRAME: &str = "__rust_begin_short_backtrace";

/// Installs the panic hook, once per process, in front of the hook installed before it.
///
/// Must not be called from a panicking thread, where the standard library refuses to replace the hook.
pub(crate) fn install_panic_hook() {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| {
        let previous = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            log_panic(info);
            previous(info);
        }));
    });
}

fn log_panic(info: &PanicHookInfo<'_>) {
    let report = PanicReport {
        info,
        backtrace: capture_backtrace(),
    };
    dispatch_unfiltered(Level::Error, PANIC_MODULE, format_args!("{report}"));
}

/// Development builds always capture a backtrace; release builds only when `RUST_BACKTRACE` asks for one.
fn capture_backtrace() -> Backtrace {
    if cfg!(debug_assertions) {
        Backtrace::force_capture()
    } else {
        Backtrace::capture()
    }
}

/// The message of a panic record: location and payload, then the backtrace on the following lines.
struct PanicReport<'a> {
    info: &'a PanicHookInfo<'a>,
    backtrace: Backtrace,
}

impl fmt::Display for PanicReport<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("panicked")?;
        if let Some(location) = self.info.location() {
            write!(f, " at {location}")?;
        }
        let payload = self.info.payload_as_str().unwrap_or(NON_STRING_PAYLOAD);
        write!(f, ": {payload}")?;
        if self.backtrace.status() == BacktraceStatus::Captured {
            let rendered = self.backtrace.to_string();
            write!(
                f,
                "\nstack backtrace:\n{}",
                panicking_code_frames(&rendered)
            )?;
        }
        Ok(())
    }
}

/// The frames of a rendered backtrace between the panic machinery and the thread start-up, as in the short
/// backtraces of the default hook. The whole backtrace when those frames cannot be found, for instance in a
/// binary stripped of its symbols.
fn panicking_code_frames(rendered: &str) -> &str {
    let frame_starts: Vec<(usize, &str)> = rendered
        .split_inclusive('\n')
        .scan(0, |offset, line| {
            let start = *offset;
            *offset += line.len();
            Some((start, line))
        })
        .filter(|(_, line)| is_frame_header(line))
        .collect();
    let first = frame_starts
        .iter()
        .position(|(_, header)| header.contains(PANIC_MACHINERY_FRAME))
        .map_or(0, |entry| entry + 1);
    let start = frame_starts.get(first).map_or(0, |&(start, _)| start);
    let end = frame_starts[first..]
        .iter()
        .find(|(_, header)| header.contains(THREAD_START_FRAME))
        .map_or(rendered.len(), |&(end, _)| end);
    rendered[start..end].trim_end()
}

/// Whether `line` starts a frame of a rendered backtrace (`  12: symbol`) rather than giving its source
/// location (`        at file:line`).
fn is_frame_header(line: &str) -> bool {
    line.trim_start().split_once(':').is_some_and(|(index, _)| {
        !index.is_empty() && index.bytes().all(|byte| byte.is_ascii_digit())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A backtrace as rendered by the standard library, with the panic machinery and the thread start-up.
    const RENDERED: &str = "\
   0: std::backtrace::Backtrace::force_capture
             at /rustc/library/std/src/backtrace.rs:312
   1: std::sys::backtrace::__rust_end_short_backtrace
             at /rustc/library/std/src/sys/backtrace.rs:182
   2: game::spawn_wave
             at ./src/waves.rs:42
   3: game::main::closure$0
   4: std::sys::backtrace::__rust_begin_short_backtrace
             at /rustc/library/std/src/sys/backtrace.rs:166
   5: RtlUserThreadStart
";

    #[test]
    fn frames_between_panic_machinery_and_thread_start_are_kept() {
        assert_eq!(
            panicking_code_frames(RENDERED),
            "   2: game::spawn_wave\n             at ./src/waves.rs:42\n   3: game::main::closure$0"
        );
    }

    #[test]
    fn backtrace_without_the_markers_is_kept_whole() {
        let stripped = "   0: <unknown>\n   1: <unknown>\n";
        assert_eq!(panicking_code_frames(stripped), stripped.trim_end());
    }

    #[test]
    fn source_locations_are_not_frame_headers() {
        assert!(is_frame_header("  12: game::main"));
        assert!(!is_frame_header(r"             at C:\game\src\main.rs:3"));
        assert!(!is_frame_header("stack backtrace:"));
    }
}
