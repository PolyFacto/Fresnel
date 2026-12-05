//! The error returned when SDL fails.

use std::error;
use std::fmt;

/// An operation of SDL failed: starting it, opening a window or changing it.
///
/// The message is the one SDL gives, in English.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    message: String,
}

impl Error {
    /// An error with the given message.
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    /// The message given by SDL.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "SDL failed: {}", self.message)
    }
}

impl error::Error for Error {}

impl From<sdl3::Error> for Error {
    fn from(error: sdl3::Error) -> Self {
        Self::new(error.to_string())
    }
}

impl From<sdl3::IntegerOrSdlError> for Error {
    fn from(error: sdl3::IntegerOrSdlError) -> Self {
        Self::new(error.to_string())
    }
}

impl From<sdl3::video::WindowBuildError> for Error {
    fn from(error: sdl3::video::WindowBuildError) -> Self {
        Self::new(error.to_string())
    }
}
