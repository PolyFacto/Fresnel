//! The log file of the current run, and the logs of the previous runs kept next to it.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::time;

/// Extension of the log files.
const LOG_EXTENSION: &str = "log";

/// Number of logs of previous runs kept next to the log of the current run.
const KEPT_PREVIOUS_LOGS: usize = 5;

/// The log file of this run, opened by [`open`].
pub(crate) struct LogFile {
    pub(crate) file: File,
    /// Why the logs of the previous runs could not be kept or deleted, if they could not. The
    /// game still logs: the error is written to the new log instead.
    pub(crate) rotation_error: Option<io::Error>,
}

/// Creates the log file of this run, `<directory>/<game_name>.log`, after [`rotate`].
pub(crate) fn open(directory: &Path, game_name: &str) -> io::Result<LogFile> {
    fs::create_dir_all(directory)?;
    let current = directory.join(format!("{game_name}.{LOG_EXTENSION}"));
    let rotation_error = rotate(directory, game_name, &current).err();
    Ok(LogFile {
        file: File::create(current)?,
        rotation_error,
    })
}

/// Renames the log of the previous run, `current`, to `<game_name>_<date>.log`, with the date it
/// was last written, then deletes the oldest of these logs so that [`KEPT_PREVIOUS_LOGS`] remain.
fn rotate(directory: &Path, game_name: &str, current: &Path) -> io::Result<()> {
    if let Some(modified) = modified_time(current)? {
        let date = time::format_file_date(modified);
        let previous = directory.join(format!("{game_name}_{date}.{LOG_EXTENSION}"));
        fs::rename(current, previous)?;
    }
    delete_oldest_logs(directory, game_name)
}

/// When the file at `path` was last written, or `None` if it does not exist.
fn modified_time(path: &Path) -> io::Result<Option<SystemTime>> {
    match fs::metadata(path) {
        Ok(metadata) => metadata.modified().map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Deletes the oldest logs of previous runs, so that [`KEPT_PREVIOUS_LOGS`] remain.
fn delete_oldest_logs(directory: &Path, game_name: &str) -> io::Result<()> {
    let mut previous = previous_logs(directory, game_name)?;
    // The dates in the names sort the logs from the oldest to the newest.
    previous.sort_unstable();
    let excess = previous.len().saturating_sub(KEPT_PREVIOUS_LOGS);
    for path in &previous[..excess] {
        fs::remove_file(path)?;
    }
    Ok(())
}

/// The logs of previous runs of the game in `directory`, in no particular order.
fn previous_logs(directory: &Path, game_name: &str) -> io::Result<Vec<PathBuf>> {
    let mut logs = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let file_name = entry.file_name();
        let Some(date) = file_name
            .to_str()
            .and_then(|name| name.strip_prefix(game_name))
            .and_then(|name| name.strip_prefix('_'))
            .and_then(|name| name.strip_suffix(LOG_EXTENSION))
            .and_then(|name| name.strip_suffix('.'))
        else {
            continue;
        };
        // The date check keeps the logs of another game whose name starts with this one.
        if time::is_file_date(date) && entry.file_type()?.is_file() {
            logs.push(entry.path());
        }
    }
    Ok(logs)
}
