//! Crash reports: a panic hook that writes what happened, and the last lines of the logs, to a
//! file.

use std::backtrace::Backtrace;
use std::env::consts::{ARCH, OS};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::panic::{self, PanicHookInfo};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::SystemTime;

use crate::logger::{self, Logger};
use crate::{Config, ENGINE_VERSION, time};

/// Folder of the crash reports, inside the folder of the logs.
const CRASH_DIRECTORY: &str = "crashes";

/// Message shown for a panic whose payload is not a string.
const UNKNOWN_MESSAGE: &str = "<no message>";

/// Location shown for a panic that has none.
const UNKNOWN_LOCATION: &str = "<unknown location>";

/// Writes a crash report each time a thread panics.
pub(crate) struct Reporter {
    logger: &'static Logger,
    /// Folder of the crash reports.
    directory: PathBuf,
    game_name: String,
    game_version: String,
}

impl Reporter {
    /// A reporter that writes to the crash folder of `config`, with the recent lines of `logger`.
    pub(crate) fn new(logger: &'static Logger, config: Config) -> Self {
        Self {
            logger,
            directory: config.directory.join(CRASH_DIRECTORY),
            game_name: config.game_name,
            game_version: config.game_version,
        }
    }

    /// Installs the panic hook. The hook installed before it still runs, after the report.
    pub(crate) fn install(self) {
        let previous = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            self.on_panic(info);
            previous(info);
        }));
    }

    /// Logs the panic, then writes its crash report.
    fn on_panic(&self, info: &PanicHookInfo<'_>) {
        let thread = thread::current();
        let thread_name = logger::thread_name(&thread);
        let message = info.payload_as_str().unwrap_or(UNKNOWN_MESSAGE);
        let location = info
            .location()
            .map_or_else(|| UNKNOWN_LOCATION.to_owned(), ToString::to_string);
        // Logged first, so that the report shows it among the last lines.
        log::error!("thread '{thread_name}' panicked at {location}: {message}");
        match self.write_report(thread_name, message, &location) {
            Ok(path) => log::error!("crash report written to {}", path.display()),
            Err(error) => log::error!("the crash report could not be written: {error}"),
        }
        crate::flush();
    }

    /// Writes the crash report of a panic, and returns its path.
    fn write_report(
        &self,
        thread_name: &str,
        message: &str,
        location: &str,
    ) -> io::Result<PathBuf> {
        let now = SystemTime::now();
        fs::create_dir_all(&self.directory)?;
        let (path, file) = create_report_file(&self.directory, now)?;
        let mut out = BufWriter::new(file);
        writeln!(out, "Crash report")?;
        writeln!(out)?;
        writeln!(out, "Game:     {} {}", self.game_name, self.game_version)?;
        writeln!(out, "Engine:   fresnel {ENGINE_VERSION}")?;
        writeln!(out, "Date:     {}", time::format_date(now))?;
        writeln!(out, "Platform: {OS} {ARCH}")?;
        writeln!(out, "Thread:   {thread_name}")?;
        writeln!(out, "Panic:    {message}")?;
        writeln!(out, "Location: {location}")?;
        writeln!(out)?;
        writeln!(out, "Backtrace:")?;
        writeln!(out, "{}", Backtrace::force_capture())?;
        writeln!(out, "Last log lines:")?;
        self.logger.write_recent_lines(&mut out)?;
        out.flush()?;
        Ok(path)
    }
}

/// Creates a new report file, `crash_<date>.txt`, numbered if several threads panic at once.
fn create_report_file(directory: &Path, now: SystemTime) -> io::Result<(PathBuf, File)> {
    let date = time::format_file_date(now);
    let mut path = directory.join(format!("crash_{date}.txt"));
    let mut number = 1;
    loop {
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                number += 1;
                path = directory.join(format!("crash_{date}_{number}.txt"));
            }
            Err(error) => return Err(error),
        }
    }
}
