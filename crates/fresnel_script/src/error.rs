//! Why scripting cannot be set up.

use std::fmt;
use std::io;

/// Why scripting cannot be set up for a game. Errors of the scripts themselves are not returned: they are
/// reported in the log, and the game runs on.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The virtual machine cannot be set up, which only a lack of memory causes.
    Vm(mlua::Error),
    /// The system cannot start the thread that stops scripts running too long.
    Watchdog(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Vm(error) => write!(f, "cannot set up the scripts' virtual machine: {error}"),
            Self::Watchdog(error) => {
                write!(f, "cannot start the scripts' watchdog thread: {error}")
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Vm(error) => Some(error),
            Self::Watchdog(error) => Some(error),
        }
    }
}
