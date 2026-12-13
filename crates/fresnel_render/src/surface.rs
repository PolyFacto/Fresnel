//! The window's surface: the images the GPU draws into and the display shows, kept in step with the window.

use std::sync::Arc;
use std::time::Duration;

use fresnel_core::log::Level;
use fresnel_core::math::UVec2;
use fresnel_core::{debug, info, log_every, warn};
use wgpu::rwh::{HasDisplayHandle, HasWindowHandle};
use wgpu::{
    CompositeAlphaMode, CurrentSurfaceTexture, Device, Instance, PresentMode, Surface,
    SurfaceColorSpace, SurfaceConfiguration, SurfaceTexture, TextureFormat, TextureUsages,
};

use crate::error::Error;
use crate::gpu::Gpu;
use crate::present::{present_mode, surface_format};

/// Interval between two reports of frames the surface could not give, which may repeat every frame.
const SKIPPED_FRAME_REPORT_INTERVAL: Duration = Duration::from_secs(1);

/// Frames the CPU may prepare ahead of the display. Two keeps the GPU busy while the CPU prepares the next
/// frame; more would add a frame of input latency.
const MAX_FRAME_LATENCY: u32 = 2;

/// A window the GPU can draw into: what `wgpu` needs to create, and recreate, the window's surface.
pub(crate) trait WindowTarget: HasWindowHandle + HasDisplayHandle + Send + Sync {}

impl<W: HasWindowHandle + HasDisplayHandle + Send + Sync> WindowTarget for W {}

/// Creates a surface for `window`.
///
/// # Errors
///
/// [`Error::Surface`] if the graphics API cannot create one.
pub(crate) fn create_surface(
    instance: &Instance,
    window: &Arc<dyn WindowTarget>,
) -> Result<Surface<'static>, Error> {
    instance
        .create_surface(Arc::clone(window))
        .map_err(|source| Error::Surface {
            source: Box::new(source),
        })
}

/// What the surface's images are used for: drawn into; with the `dev` feature, copied from too, to capture frames,
/// where the GPU allows it.
fn surface_usage(supported: TextureUsages) -> TextureUsages {
    let copied = if cfg!(feature = "dev") {
        supported & TextureUsages::COPY_SRC
    } else {
        TextureUsages::empty()
    };
    TextureUsages::RENDER_ATTACHMENT | copied
}

/// The window's surface and how it is configured.
///
/// A surface of zero size cannot be configured: while the window is minimized, the surface stays as it was and
/// gives no frame.
pub(crate) struct WindowSurface {
    window: Arc<dyn WindowTarget>,
    surface: Surface<'static>,
    config: SurfaceConfiguration,
    supported_present_modes: Vec<PresentMode>,
    is_vsync_enabled: bool,
    /// Whether the surface holds the configuration: false while the window has no area.
    is_configured: bool,
    /// Whether the last frame came from a surface the display no longer matches: it is configured again after
    /// that frame is presented.
    is_suboptimal: bool,
}

impl WindowSurface {
    /// Configures `surface`, created for `window`, at `width`×`height` pixels, for `gpu`.
    ///
    /// # Errors
    ///
    /// [`Error::NoAdapter`] if the GPU reports no pixel format for the surface: it cannot present to it.
    pub(crate) fn new(
        window: Arc<dyn WindowTarget>,
        surface: Surface<'static>,
        gpu: &Gpu,
        (width, height): (u32, u32),
        is_vsync_enabled: bool,
    ) -> Result<Self, Error> {
        let capabilities = surface.get_capabilities(&gpu.adapter);
        let format = surface_format(&capabilities.formats).ok_or(Error::NoAdapter)?;
        let present_mode = present_mode(is_vsync_enabled, &capabilities.present_modes);
        info!("surface: {format:?}, {present_mode:?}");
        let config = SurfaceConfiguration {
            usage: surface_usage(capabilities.usages),
            format,
            color_space: SurfaceColorSpace::Auto,
            width,
            height,
            present_mode,
            desired_maximum_frame_latency: MAX_FRAME_LATENCY,
            alpha_mode: CompositeAlphaMode::Auto,
            view_formats: Vec::new(),
        };
        let mut window_surface = Self {
            window,
            surface,
            config,
            supported_present_modes: capabilities.present_modes,
            is_vsync_enabled,
            is_configured: false,
            is_suboptimal: false,
        };
        window_surface.configure(&gpu.device);
        Ok(window_surface)
    }

    /// The format of the surface's images: what pipelines drawing into them render to.
    pub(crate) fn format(&self) -> TextureFormat {
        self.config.format
    }

    /// Whether the surface's images can be copied from: frames captured ([`FrameCapture`](crate::frame_capture)).
    #[cfg(feature = "dev")]
    pub(crate) fn can_be_copied(&self) -> bool {
        self.config.usage.contains(TextureUsages::COPY_SRC)
    }

    /// Width and height of the surface's images, in physical pixels.
    pub(crate) fn size(&self) -> UVec2 {
        UVec2::new(self.config.width, self.config.height)
    }

    /// Follows the window to `width`×`height` pixels; nothing changes if it already has that size.
    pub(crate) fn resize(&mut self, device: &Device, width: u32, height: u32) {
        if (self.config.width, self.config.height) == (width, height) && self.is_configured {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.configure(device);
    }

    /// Turns VSync on or off; nothing changes if it already is.
    pub(crate) fn set_vsync(&mut self, device: &Device, is_vsync_enabled: bool) {
        if self.is_vsync_enabled == is_vsync_enabled {
            return;
        }
        self.is_vsync_enabled = is_vsync_enabled;
        self.config.present_mode = present_mode(is_vsync_enabled, &self.supported_present_modes);
        info!(
            "VSync {}: {:?}",
            if is_vsync_enabled { "on" } else { "off" },
            self.config.present_mode
        );
        self.configure(device);
    }

    /// The image to draw the next frame into, or `None` if there is none to draw this frame: the window has no
    /// area, the display is not ready, or the surface had to be configured or recreated.
    ///
    /// # Errors
    ///
    /// [`Error::Surface`] if the surface was lost and cannot be recreated.
    pub(crate) fn acquire(
        &mut self,
        instance: &Instance,
        device: &Device,
    ) -> Result<Option<SurfaceTexture>, Error> {
        if !self.is_configured {
            return Ok(None);
        }
        match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(frame) => Ok(Some(frame)),
            CurrentSurfaceTexture::Suboptimal(frame) => {
                self.is_suboptimal = true;
                Ok(Some(frame))
            }
            CurrentSurfaceTexture::Timeout | CurrentSurfaceTexture::Occluded => {
                log_every!(
                    SKIPPED_FRAME_REPORT_INTERVAL,
                    Level::Debug,
                    "frame skipped: the display gave no image in time"
                );
                Ok(None)
            }
            CurrentSurfaceTexture::Outdated => {
                debug!("surface outdated, configured again");
                self.configure(device);
                Ok(None)
            }
            CurrentSurfaceTexture::Lost => {
                warn!("surface lost, created again");
                self.surface = create_surface(instance, &self.window)?;
                self.configure(device);
                Ok(None)
            }
            CurrentSurfaceTexture::Validation => {
                log_every!(
                    SKIPPED_FRAME_REPORT_INTERVAL,
                    Level::Error,
                    "frame skipped: the surface rejected the request for an image"
                );
                Ok(None)
            }
        }
    }

    /// After a frame is presented: configures the surface again if that frame came out suboptimal.
    pub(crate) fn after_present(&mut self, device: &Device) {
        if self.is_suboptimal {
            self.is_suboptimal = false;
            debug!("surface suboptimal, configured again");
            self.configure(device);
        }
    }

    /// Applies the configuration, unless the window has no area: the graphics API refuses a surface of zero
    /// size, which then gives no frame until the window is restored.
    fn configure(&mut self, device: &Device) {
        self.is_configured = self.config.width > 0 && self.config.height > 0;
        if self.is_configured {
            self.surface.configure(device, &self.config);
        }
    }
}
