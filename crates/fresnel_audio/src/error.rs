//! Why the audio cannot be set up.

use std::fmt;
use std::io;

/// Why the audio cannot be set up. The lack of a device is not one: the game then plays silently, and uses a
/// device as soon as one appears.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The system cannot start the thread that drives the device.
    Thread(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Thread(error) => write!(f, "cannot start the audio device thread: {error}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Thread(error) => Some(error),
        }
    }
}
