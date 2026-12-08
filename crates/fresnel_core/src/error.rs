//! Error type of `fresnel_core`.

use std::fmt;
use std::io;
use std::path::PathBuf;

/// Errors reported by `fresnel_core`.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// A log filter directive could not be parsed (see [`crate::log::Filter::parse`]).
    InvalidLogFilter {
        /// The offending directive, as written.
        directive: String,
    },
    /// The log file could not be created.
    LogFile {
        /// Path of the log file.
        path: PathBuf,
        /// Underlying I/O error.
        source: io::Error,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLogFilter { directive } => write!(
                f,
                "invalid log filter directive `{directive}`: expected `level` or `module=level`, \
                 with level one of off, error, warn, info, debug, trace"
            ),
            Self::LogFile { path, source } => {
                write!(f, "cannot create log file `{}`: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidLogFilter { .. } => None,
            Self::LogFile { source, .. } => Some(source),
        }
    }
}
