//! Error type of `fresnel_render`.

use std::fmt;

use crate::adapter::BACKEND_VARIABLE;

/// Errors reported by `fresnel_render`.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// `FRESNEL_GPU_BACKEND` names a graphics API the engine does not render through.
    UnknownBackend {
        /// The variable's value.
        name: String,
    },
    /// No surface could be created for the window.
    Surface {
        /// Underlying graphics API error (boxed: the engine does not expose wgpu's types).
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    /// No GPU can present to the window, through the graphics APIs allowed.
    NoAdapter,
    /// The GPU refused to open a device.
    Device {
        /// Underlying graphics API error (boxed: the engine does not expose wgpu's types).
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    /// The GPU device stopped working (driver crash or update, GPU removed): nothing more can be drawn.
    DeviceLost {
        /// What the driver reported.
        message: String,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownBackend { name } => write!(
                f,
                "{BACKEND_VARIABLE}={name} names no supported graphics API (vulkan or dx12)"
            ),
            Self::Surface { source } => write!(f, "cannot create the window's surface: {source}"),
            Self::NoAdapter => write!(f, "no GPU can draw to the window"),
            Self::Device { source } => write!(f, "cannot open the GPU: {source}"),
            Self::DeviceLost { message } => write!(f, "GPU lost: {message}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Surface { source } | Self::Device { source } => Some(source.as_ref()),
            Self::UnknownBackend { .. } | Self::NoAdapter | Self::DeviceLost { .. } => None,
        }
    }
}
