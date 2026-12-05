//! The creation of the surface on the window: the only `unsafe` code of the crate.
//!
//! wgpu creates a surface safely only on a window that can be sent to other threads, which the
//! window of SDL cannot. It takes the raw handles of the window instead, through an `unsafe`
//! call whose contract is that the window outlives the surface: the surface returned borrows the
//! window, so the borrow checker upholds it.

use fresnel_platform::Window;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use crate::RenderError;

/// Creates a surface of `instance` on `window`, which it borrows for as long as it lives.
pub(crate) fn create_surface<'window>(
    instance: &wgpu::Instance,
    window: &'window Window,
) -> Result<wgpu::Surface<'window>, RenderError> {
    let target = wgpu::SurfaceTargetUnsafe::RawHandle {
        raw_display_handle: Some(window.display_handle()?.as_raw()),
        raw_window_handle: window.window_handle()?.as_raw(),
    };
    // SAFETY: the handles name `window`, which the returned surface borrows for `'window`: the
    // window cannot be dropped, which would destroy the native window, before the surface is.
    let surface = unsafe { instance.create_surface_unsafe(target) }?;
    Ok(surface)
}
