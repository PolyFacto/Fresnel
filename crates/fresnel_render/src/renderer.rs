//! The renderer: draws each frame of the game into the window.

use std::sync::Arc;

use fresnel_core::{profile_count, profile_scope};
use fresnel_ecs::World;
use wgpu::rwh::{HasDisplayHandle, HasWindowHandle};
use wgpu::{
    CommandEncoderDescriptor, Instance, LoadOp, Operations, RenderPassColorAttachment,
    RenderPassDescriptor, StoreOp, SurfaceTexture, TextureViewDescriptor,
};

use crate::adapter::{backends_from_env, choose_adapter, create_instance};
use crate::camera::Camera;
use crate::clear_color::ClearColor;
use crate::debug_lines::DebugLines;
use crate::error::Error;
use crate::gpu::Gpu;
use crate::line_pass::LinePass;
use crate::surface::{WindowSurface, WindowTarget, create_surface};
use crate::view_uniform::ViewUniform;

/// Draws the game into a window, through the GPU it chose for it.
///
/// The windowed runner of `fresnel_platform` creates it with the window, keeps it the window's size, and calls
/// [`render`](Self::render) after the presentation of each visible frame. Games do not call it: they describe
/// what to draw through resources ([`ClearColor`], [`Camera`], [`DebugLines`]).
pub struct Renderer {
    instance: Instance,
    gpu: Gpu,
    surface: WindowSurface,
    view: ViewUniform,
    lines: LinePass,
}

impl Renderer {
    /// Opens the GPU that suits `window` best, and its surface, `width`×`height` physical pixels, with VSync on
    /// or off. Logs the GPU chosen and how the surface presents.
    ///
    /// The engine prefers a discrete GPU, then Vulkan over DX12; the `FRESNEL_GPU_BACKEND` environment variable
    /// (`vulkan` or `dx12`) restricts it to one graphics API. Blocks until the GPU is open.
    ///
    /// # Errors
    ///
    /// - [`Error::UnknownBackend`] if `FRESNEL_GPU_BACKEND` names no supported graphics API.
    /// - [`Error::Surface`] if no surface can be created for `window`.
    /// - [`Error::NoAdapter`] if no GPU can present to it.
    /// - [`Error::Device`] if the chosen GPU refuses to open.
    pub fn new<W>(window: W, width: u32, height: u32, is_vsync_enabled: bool) -> Result<Self, Error>
    where
        W: HasWindowHandle + HasDisplayHandle + Send + Sync + 'static,
    {
        let backends = backends_from_env()?;
        let instance = create_instance(backends);
        let window: Arc<dyn WindowTarget> = Arc::new(window);
        let surface = create_surface(&instance, &window)?;
        let gpu = Gpu::open(choose_adapter(&instance, backends, &surface)?)?;
        let surface = WindowSurface::new(window, surface, &gpu, (width, height), is_vsync_enabled)?;
        let view = ViewUniform::new(&gpu.device);
        let lines = LinePass::new(&gpu.device, surface.format(), &view);
        Ok(Self {
            instance,
            gpu,
            surface,
            view,
            lines,
        })
    }

    /// Follows the window to `width`×`height` physical pixels. At zero size (minimized), frames draw nothing
    /// until the window has an area again.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.surface.resize(&self.gpu.device, width, height);
    }

    /// Turns VSync on (frames wait for the display's refresh and never tear) or off (frames show as soon as
    /// they are drawn).
    pub fn set_vsync(&mut self, is_vsync_enabled: bool) {
        self.surface.set_vsync(&self.gpu.device, is_vsync_enabled);
    }

    /// Draws a frame of `world` and presents it: clears it to [`ClearColor`], then draws [`DebugLines`] through
    /// the [`Camera`] (each one's default when the world lacks it). With VSync on, waits for the display when frames come faster
    /// than it shows them.
    ///
    /// The frame is skipped, without error, when there is nothing to draw into: the window has no area, the
    /// display is not ready, or the surface had to be configured again.
    ///
    /// # Errors
    ///
    /// - [`Error::DeviceLost`] if the GPU stopped working: nothing more can be drawn.
    /// - [`Error::Surface`] if the window's surface was lost and cannot be created again.
    pub fn render(&mut self, world: &World) -> Result<(), Error> {
        self.gpu.check()?;
        let frame = {
            profile_scope!("render.acquire");
            self.surface.acquire(&self.instance, &self.gpu.device)?
        };
        let Some(frame) = frame else {
            profile_count!("render.skipped_frames", 1);
            return Ok(());
        };
        let clear_color = world.resource::<ClearColor>().copied().unwrap_or_default();
        self.prepare(world);
        self.submit(&frame, clear_color);
        {
            profile_scope!("render.present");
            self.gpu.queue.present(frame);
        }
        self.surface.after_present(&self.gpu.device);
        Ok(())
    }

    /// Copies what the frame draws from `world` to the GPU: the camera, the debug lines.
    fn prepare(&mut self, world: &World) {
        let camera = world.resource::<Camera>().copied().unwrap_or_default();
        let view = camera.view(self.surface.size());
        self.view.write(&self.gpu.queue, view.view_projection());
        let vertices = world
            .resource::<DebugLines>()
            .map_or(&[][..], DebugLines::vertices);
        self.lines
            .prepare(&self.gpu.device, &self.gpu.queue, vertices);
    }

    /// Records the frame's GPU work into `frame` and submits it.
    fn submit(&self, frame: &SurfaceTexture, clear_color: ClearColor) {
        profile_scope!("render.submit");
        let view = frame.texture.create_view(&TextureViewDescriptor::default());
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&CommandEncoderDescriptor {
                label: Some("render.frame"),
            });
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("render.frame"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(clear_color.0.to_wgpu()),
                    store: StoreOp::Store,
                },
            })],
            ..RenderPassDescriptor::default()
        });
        self.lines.draw(&mut pass, &self.view);
        drop(pass);
        self.gpu.queue.submit([encoder.finish()]);
    }
}
