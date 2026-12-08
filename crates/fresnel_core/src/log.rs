//! Engine logging.
//!
//! Engine and game code log through the macros [`error!`](crate::error), [`warn!`](crate::warn),
//! [`info!`](crate::info), [`debug!`](crate::debug), [`trace!`](crate::trace), [`log!`](crate::log!) and,
//! for messages that may repeat every frame, [`log_every!`](crate::log_every). Never `println!`.
//!
//! Each line carries a UTC timestamp, the level, the thread and the module path of the call site:
//!
//! ```text
//! 2026-12-08T10:15:32.123Z WARN  [main] fresnel_render::pipeline: atlas reloaded
//! ```
//!
//! [`init`] chooses the outputs (colored console, plain-text file) and the [`Filter`], which can be set
//! per module at runtime. In release builds, `debug!` and `trace!` are compiled out ([`STATIC_MAX_LEVEL`]).
//! A call filtered out at runtime costs one atomic load and a comparison.
//!
//! Once [`init`] has run, panics are written to the outputs too, so that a log file holds the crash it ends
//! with.
//!
//! Design notes: `docs/architecture/logging.md`.

mod config;
mod console;
mod dispatch;
mod filter;
mod format;
mod level;
mod macros;
mod output;
mod panic_hook;
mod rate_limit;
mod record;
mod timestamp;

pub use config::{LogConfig, init};
pub use filter::{FILTER_ENV_VAR, Filter};
pub use level::{Level, LevelFilter, STATIC_MAX_LEVEL};

/// Implementation details of the logging macros. Not part of the public API.
#[doc(hidden)]
pub mod __private {
    pub use super::dispatch::{dispatch, is_enabled};
    pub use super::rate_limit::{RateLimiter, SuppressedSuffix};
}
