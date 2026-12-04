//! The logger: formats each line, and writes it to the log file, to the console and to the recent
//! lines kept for the crash reports.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::{self, Thread};
use std::time::Instant;

use log::{Level, Log, Metadata, Record};

/// Number of the last lines kept in memory, and copied into a crash report.
const RECENT_LINES: usize = 100;

/// Width of the time since the start, in characters, so that the lines stay aligned.
const ELAPSED_WIDTH: usize = 10;

/// Decimals of the time since the start, in seconds: milliseconds.
const ELAPSED_DECIMALS: usize = 3;

/// Width of the level, the longest one being `ERROR` and `DEBUG`.
const LEVEL_WIDTH: usize = 5;

/// Name shown for a thread that has none.
const UNNAMED_THREAD: &str = "<unnamed>";

thread_local! {
    /// Buffer each thread formats its lines into, reused from one line to the next.
    ///
    /// Lines are formatted before the lock is taken: a value that panics while being formatted
    /// must not leave the lock held, since the panic hook logs too.
    static LINE: RefCell<String> = const { RefCell::new(String::new()) };
}

/// The name of `thread`, as shown in the logs and in the crash reports.
pub(crate) fn thread_name(thread: &Thread) -> &str {
    thread.name().unwrap_or(UNNAMED_THREAD)
}

/// Writes the lines of the logs, from every thread.
pub(crate) struct Logger {
    /// When the logs started: each line shows the time elapsed since.
    start: Instant,
    /// Whether each line is also written to the standard error output.
    console: bool,
    state: Mutex<State>,
}

/// What the threads share when they write a line.
struct State {
    file: BufWriter<File>,
    /// The last lines written, oldest first. Their buffers are reused once there are
    /// [`RECENT_LINES`] of them.
    recent: VecDeque<String>,
}

impl Logger {
    /// A logger that writes to `file`, and to the console if `console` is set.
    pub(crate) fn new(file: File, console: bool) -> Self {
        Self {
            start: Instant::now(),
            console,
            state: Mutex::new(State {
                file: BufWriter::new(file),
                recent: VecDeque::with_capacity(RECENT_LINES),
            }),
        }
    }

    /// Writes the recent lines to `out`, oldest first.
    pub(crate) fn write_recent_lines(&self, out: &mut impl Write) -> io::Result<()> {
        let state = self.lock();
        for line in &state.recent {
            out.write_all(line.as_bytes())?;
        }
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // A thread that panicked while holding the lock left the state whole: lines are written
        // in one call each.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Formats `record` into `line`, then writes it.
    fn write_record(&self, line: &mut String, record: &Record<'_>) {
        line.clear();
        let elapsed = self.start.elapsed().as_secs_f64();
        let thread = thread::current();
        // Writing to a `String` cannot fail.
        let _ = writeln!(
            line,
            "[{elapsed:>ELAPSED_WIDTH$.ELAPSED_DECIMALS$}s] {level:<LEVEL_WIDTH$} [{thread}] {target}: {message}",
            level = record.level(),
            thread = thread_name(&thread),
            target = record.target(),
            message = record.args(),
        );
        self.write_line(line, record.level() <= Level::Warn);
    }

    /// Writes a formatted line, then flushes the file if `flush` is set.
    fn write_line(&self, line: &str, flush: bool) {
        let mut state = self.lock();
        // A line that cannot be written is dropped: the logger has nowhere to report it.
        let _ = state.file.write_all(line.as_bytes());
        if flush {
            let _ = state.file.flush();
        }
        if self.console {
            let _ = io::stderr().write_all(line.as_bytes());
        }
        state.remember(line);
    }
}

impl State {
    /// Keeps `line` among the recent lines, in place of the oldest one when they are full.
    fn remember(&mut self, line: &str) {
        let mut kept = if self.recent.len() < RECENT_LINES {
            String::new()
        } else {
            self.recent.pop_front().unwrap_or_default()
        };
        kept.clear();
        kept.push_str(line);
        self.recent.push_back(kept);
    }
}

impl Log for Logger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let written = LINE.try_with(|line| {
            let Ok(mut line) = line.try_borrow_mut() else {
                return false;
            };
            self.write_record(&mut line, record);
            true
        });
        // The buffer of the thread is in use, by a value that logs while being formatted, or
        // already destroyed, at the exit of the thread: the line gets a buffer of its own.
        if written != Ok(true) {
            self.write_record(&mut String::new(), record);
        }
    }

    fn flush(&self) {
        let _ = self.lock().file.flush();
    }
}
