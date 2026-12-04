//! Logs of the Fresnel engine, written to a file, and crash reports.
//!
//! A game calls [`init`] once, at its start. From then on, the messages logged with [`error!`],
//! [`warn!`], [`info!`], [`debug!`] and [`trace!`] are written to the log file of the game, and to
//! the console. When a thread panics, a crash report is written next to the logs.
//!
//! The macros are those of the [`log`](https://crates.io/crates/log) facade: the dependencies that
//! log through it, such as wgpu, write to the same file. Before [`init`], messages are dropped.
//!
//! How to log, where the files go and how to read a crash report is described in
//! `docs/engine/procedures/log.md`.
//!
//! # Examples
//!
//! ```
//! let tick = 42;
//! fresnel_log::info!("tick {tick} started");
//! fresnel_log::warn!("tick {tick} took longer than expected");
//! ```

mod crash;
mod file;
mod logger;
mod time;

use std::error::Error;
use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

pub use log::{Level, LevelFilter, debug, error, info, trace, warn};

use crate::crash::Reporter;
use crate::logger::Logger;

/// Version of the engine, shown in the log file and in the crash reports.
const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Set by the first call to [`init`] that gets past its checks.
static INITIALISED: AtomicBool = AtomicBool::new(false);

/// Settings of the logs, given to [`init`].
#[derive(Clone, Debug)]
pub struct Config {
    /// Folder of the log files and of the crash reports. It is created if it does not exist.
    pub directory: PathBuf,
    /// Name of the game. It names the log file, `<game_name>.log`, so it must be a valid file
    /// name, and it is shown in the crash reports.
    pub game_name: String,
    /// Version of the game, shown in the log file and in the crash reports.
    pub game_version: String,
    /// Most detailed level written: the messages of a more detailed level are dropped.
    pub max_level: LevelFilter,
    /// Whether each line is also written to the standard error output.
    pub console: bool,
}

impl Config {
    /// Settings with the default level and the console output on.
    ///
    /// The default level is [`LevelFilter::Debug`] in debug builds, and [`LevelFilter::Info`] in
    /// release builds.
    #[must_use]
    pub fn new(
        directory: impl Into<PathBuf>,
        game_name: impl Into<String>,
        game_version: impl Into<String>,
    ) -> Self {
        Self {
            directory: directory.into(),
            game_name: game_name.into(),
            game_version: game_version.into(),
            max_level: if cfg!(debug_assertions) {
                LevelFilter::Debug
            } else {
                LevelFilter::Info
            },
            console: true,
        }
    }
}

/// Error returned by [`init`].
#[derive(Debug)]
pub enum InitError {
    /// The logs were already initialised, by this crate or by another logger.
    AlreadyInitialised,
    /// The folder or the log file could not be created.
    Io(io::Error),
}

impl fmt::Display for InitError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyInitialised => formatter.write_str("the logs are already initialised"),
            Self::Io(error) => write!(formatter, "the log file could not be created: {error}"),
        }
    }
}

impl Error for InitError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::AlreadyInitialised => None,
            Self::Io(error) => Some(error),
        }
    }
}

impl From<io::Error> for InitError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// Starts writing the logs to a file, and the crash reports when a thread panics.
///
/// Called once, at the start of the game. The log of this run is written to
/// `<directory>/<game_name>.log`. The log of the previous run is renamed with its date, and only
/// the most recent ones are kept. Crash reports are written to `<directory>/crashes/`.
///
/// # Errors
///
/// Returns [`InitError::AlreadyInitialised`] if the logs were already initialised, and
/// [`InitError::Io`] if the folder or the log file could not be created.
///
/// # Examples
///
/// ```no_run
/// let config = fresnel_log::Config::new("logs", "my_game", "1.0.0");
/// fresnel_log::init(config).expect("the logs should start");
/// fresnel_log::info!("the game started");
/// ```
pub fn init(config: Config) -> Result<(), InitError> {
    if INITIALISED.swap(true, Ordering::AcqRel) {
        return Err(InitError::AlreadyInitialised);
    }
    let result = start(config);
    if result.is_err() {
        // Nothing was set up: a later call can try again.
        INITIALISED.store(false, Ordering::Release);
    }
    result
}

/// Writes the lines still waiting in the buffer to the log file.
///
/// Errors and warnings are written at once. The other lines are buffered: the game calls this
/// function before it exits, and may call it at the end of each frame.
pub fn flush() {
    log::logger().flush();
}

/// Opens the log file, then installs the logger and the panic hook.
fn start(config: Config) -> Result<(), InitError> {
    let log_file = file::open(&config.directory, &config.game_name)?;
    // The logger lives until the program exits, as `log` requires.
    let logger: &'static Logger = Box::leak(Box::new(Logger::new(log_file.file, config.console)));
    log::set_logger(logger).map_err(|_| InitError::AlreadyInitialised)?;
    log::set_max_level(config.max_level);
    log::info!(
        "{} {} on fresnel {ENGINE_VERSION}, started {}",
        config.game_name,
        config.game_version,
        time::format_date(std::time::SystemTime::now()),
    );
    if let Some(error) = log_file.rotation_error {
        log::warn!("the logs of the previous runs could not be rotated: {error}");
    }
    Reporter::new(logger, config).install();
    Ok(())
}
