//! Errors of the renderer.

use std::error::Error;
use std::fmt;

/// Why the [`Renderer`](crate::Renderer) could not start.
#[derive(Debug)]
#[non_exhaustive]
pub enum RenderError {
    /// The window has no native handle, for example with the offscreen video driver of SDL.
    WindowHandle(raw_window_handle::HandleError),
    /// wgpu could not create a surface on the window.
    CreateSurface(wgpu::CreateSurfaceError),
    /// No GPU, or no driver, can draw into the window.
    NoAdapter(wgpu::RequestAdapterError),
    /// The GPU refused to open a device.
    RequestDevice(wgpu::RequestDeviceError),
    /// The surface has no format the GPU can draw into.
    UnsupportedSurface,
}

impl From<raw_window_handle::HandleError> for RenderError {
    fn from(error: raw_window_handle::HandleError) -> Self {
        Self::WindowHandle(error)
    }
}

impl From<wgpu::CreateSurfaceError> for RenderError {
    fn from(error: wgpu::CreateSurfaceError) -> Self {
        Self::CreateSurface(error)
    }
}

impl From<wgpu::RequestAdapterError> for RenderError {
    fn from(error: wgpu::RequestAdapterError) -> Self {
        Self::NoAdapter(error)
    }
}

impl From<wgpu::RequestDeviceError> for RenderError {
    fn from(error: wgpu::RequestDeviceError) -> Self {
        Self::RequestDevice(error)
    }
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WindowHandle(error) => write!(f, "the window has no native handle: {error}"),
            Self::CreateSurface(error) => write!(f, "cannot draw into the window: {error}"),
            Self::NoAdapter(error) => write!(f, "no GPU can draw into the window: {error}"),
            Self::RequestDevice(error) => write!(f, "the GPU refused to open a device: {error}"),
            Self::UnsupportedSurface => f.write_str("the window has no format the GPU can draw"),
        }
    }
}

impl Error for RenderError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::WindowHandle(error) => Some(error),
            Self::CreateSurface(error) => Some(error),
            Self::NoAdapter(error) => Some(error),
            Self::RequestDevice(error) => Some(error),
            Self::UnsupportedSurface => None,
        }
    }
}
