//! Error type of `fresnel_render`.

use std::fmt;

use crate::adapter::BACKEND_VARIABLE;
use crate::texture::MAX_TEXTURE_SIDE;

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
    /// The GPU lacks a feature the engine cannot render without, such as block-compressed textures.
    MissingFeature {
        /// The features missing, as the graphics API names them.
        feature: String,
    },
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
    /// A texture has no pixel, or more than every GPU of the hardware targets holds on a side.
    TextureSize {
        /// Width asked for, in pixels.
        width: u32,
        /// Height asked for, in pixels.
        height: u32,
    },
    /// The bytes of a texture's file are not a valid image: a PNG, or a `.ftex` file this build reads.
    Image {
        /// Underlying decoding error (boxed: the engine does not expose its PNG decoder's types).
        source: Box<dyn std::error::Error + Send + Sync>,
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
            Self::MissingFeature { feature } => write!(
                f,
                "the GPU lacks what the engine needs ({feature}): update its driver, or play on another GPU"
            ),
            Self::Device { source } => write!(f, "cannot open the GPU: {source}"),
            Self::DeviceLost { message } => write!(f, "GPU lost: {message}"),
            Self::TextureSize { width, height } => write!(
                f,
                "a texture of {width}×{height} pixels cannot be drawn: each side takes 1 to {MAX_TEXTURE_SIDE} pixels"
            ),
            Self::Image { source } => write!(f, "not a valid image: {source}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Surface { source } | Self::Device { source } | Self::Image { source } => {
                Some(source.as_ref())
            }
            Self::UnknownBackend { .. }
            | Self::NoAdapter
            | Self::MissingFeature { .. }
            | Self::DeviceLost { .. }
            | Self::TextureSize { .. } => None,
        }
    }
}
