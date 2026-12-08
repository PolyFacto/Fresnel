//! Destinations of log lines: the console and the log file.

use std::fs::{self, File};
use std::io::{self, LineWriter, Write};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use super::console::console_style;
use super::format::{Style, write_line};
use super::record::Record;
use crate::Error;

/// A thread-safe destination of log lines.
///
/// Each record is formatted into a reused buffer and written with a single call, so lines from different
/// threads never interleave. Writes are synchronous: nothing is lost if the process crashes right after.
pub(crate) struct Output {
    style: Style,
    state: Mutex<OutputState>,
}

struct OutputState {
    /// Reused line buffer: no allocation per record once it has grown to the longest line.
    line: String,
    writer: Box<dyn Write + Send>,
}

impl Output {
    /// Standard error, colored when it is a terminal that supports it.
    pub(crate) fn console() -> Self {
        Self::new(Box::new(io::stderr()), console_style())
    }

    /// A plain-text file, created with its parent directories, truncated if it exists.
    /// Every line is flushed as soon as it is written.
    pub(crate) fn file(path: &Path) -> Result<Self, Error> {
        let to_error = |source| Error::LogFile {
            path: path.to_owned(),
            source,
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(to_error)?;
        }
        let file = File::create(path).map_err(to_error)?;
        Ok(Self::new(Box::new(LineWriter::new(file)), Style::Plain))
    }

    fn new(writer: Box<dyn Write + Send>, style: Style) -> Self {
        Self {
            style,
            state: Mutex::new(OutputState {
                line: String::new(),
                writer,
            }),
        }
    }

    pub(crate) fn write(&self, record: &Record<'_>) {
        // A panic while holding the lock leaves at worst a partial line in the buffer, which is cleared below.
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let OutputState { line, writer } = &mut *state;
        line.clear();
        write_line(line, record, self.style);
        // A failed write (disk full, closed console) has nowhere to be reported: the line is dropped.
        let _ = writer.write_all(line.as_bytes());
    }
}
