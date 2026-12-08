//! Logger configuration and initialization.

use std::path::PathBuf;

use super::dispatch::install;
use super::filter::Filter;
use super::output::Output;
use super::panic_hook::install_panic_hook;
use crate::Error;

/// What the logger emits, and where.
#[derive(Clone, Debug, Default)]
pub struct LogConfig {
    /// Which records are emitted. Defaults to `info` for every module.
    pub filter: Filter,
    /// Whether records are written to standard error. Defaults to `false`.
    pub is_console_enabled: bool,
    /// File receiving records, created or truncated at initialization. Defaults to none.
    pub file: Option<PathBuf>,
}

/// Configures the process-wide logger. Until it is called, every log call is discarded.
///
/// Can be called again to reconfigure the logger; the previous outputs are closed.
///
/// The first successful call also installs a panic hook: from then on, every panic is written to the outputs
/// as an `ERROR` record, whatever the filter, with a backtrace in development builds. The previously installed
/// hook still runs after it.
///
/// # Errors
///
/// [`Error::LogFile`] if the log file or its directory cannot be created. The logger is then left unchanged.
///
/// # Panics
///
/// If the first successful call is made from a panicking thread (for instance from a `Drop` implementation
/// during unwinding): the standard library refuses to replace the panic hook then.
///
/// # Examples
///
/// ```
/// use fresnel_core::log::{Filter, LogConfig};
///
/// # fn main() -> Result<(), fresnel_core::Error> {
/// fresnel_core::log::init(LogConfig {
///     // `FRESNEL_LOG=debug,fresnel_render=trace` overrides the default during development.
///     filter: Filter::from_env_or(Filter::default())?,
///     is_console_enabled: true,
///     ..LogConfig::default()
/// })?;
/// fresnel_core::info!("engine started");
/// # Ok(())
/// # }
/// ```
pub fn init(config: LogConfig) -> Result<(), Error> {
    let file = config.file.as_deref().map(Output::file).transpose()?;
    let console = config.is_console_enabled.then(Output::console);
    install(config.filter, console.into_iter().chain(file).collect());
    install_panic_hook();
    Ok(())
}
