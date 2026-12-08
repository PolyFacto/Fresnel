//! Error type of `fresnel_platform`.

use std::fmt;

use winit::error::{EventLoopError, OsError};

/// Errors reported by `fresnel_platform`.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The OS event loop could not be created or run: no display server on Linux, or a second event loop in
    /// the process.
    EventLoop {
        /// Underlying `winit` error.
        source: EventLoopError,
    },
    /// The OS refused to create the window.
    Window {
        /// Underlying `winit` error.
        source: OsError,
    },
    /// The GPU could not be opened for the window, or stopped working (see [`fresnel_render::Error`]); the
    /// window was closed.
    Render {
        /// Underlying rendering error.
        source: fresnel_render::Error,
    },
    /// A frame of the app failed (a system needs a resource the world does not hold); the window was closed.
    Frame {
        /// Underlying app error.
        source: fresnel_ecs::Error,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EventLoop { source } => write!(f, "cannot run the window's event loop: {source}"),
            Self::Window { source } => write!(f, "cannot create the window: {source}"),
            Self::Render { source } => write!(f, "cannot render, window closed: {source}"),
            Self::Frame { source } => write!(f, "frame failed, window closed: {source}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::EventLoop { source } => Some(source),
            Self::Window { source } => Some(source),
            Self::Render { source } => Some(source),
            Self::Frame { source } => Some(source),
        }
    }
}
