//! The renderer: draws each frame of the game into the window.

use std::sync::Arc;
#[cfg(feature = "profiling")]
use std::time::Duration;

use fresnel_assets::Assets;
#[cfg(feature = "profiling")]
use fresnel_core::profile::FrameProfile;
use fresnel_core::{profile_count, profile_scope, profile_set};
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
use crate::gpu_textures::GpuTextures;
use crate::gpu_timer::GpuTimer;
use crate::line_pass::LinePass;
use crate::profiling_overlay::ProfilingOverlay;
use crate::sprite_list::SpriteList;
use crate::sprite_pass::SpritePass;
use crate::surface::{WindowSurface, WindowTarget, create_surface};
use crate::texture::Texture;
use crate::view_uniform::{GpuView, ViewUniform};

/// The render pass drawing the frame: the sprites, then the debug lines over them. Also its name in the GPU
/// timings.
const MAIN_PASS: &str = "render.main";

/// The zone acquiring the frame's image, which waits for the display with VSync on.
pub(crate) const ACQUIRE_ZONE: &str = "render.acquire";

/// Draws the game into a window, through the GPU it chose for it.
///
/// The windowed runner of `fresnel_platform` creates it with the window, keeps it the window's size, and calls
/// [`render`](Self::render) after the presentation of each visible frame. Games do not call it: they describe
/// what to draw through components ([`Sprite`](crate::Sprite)) and resources ([`ClearColor`], [`Camera`],
/// [`Assets<Texture>`](fresnel_assets::Assets), [`DebugLines`]).
pub struct Renderer {
    instance: Instance,
    gpu: Gpu,
    surface: WindowSurface,
    view: ViewUniform,
    textures: GpuTextures,
    sprites: SpritePass,
    lines: LinePass,
    timer: GpuTimer,
    overlay: ProfilingOverlay,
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
        let textures = GpuTextures::new(&gpu.device, &gpu.queue);
        let sprites = SpritePass::new(&gpu.device, surface.format(), &view, &textures);
        let lines = LinePass::new(&gpu.device, surface.format(), &view);
        let timer = GpuTimer::new(&gpu.device, &gpu.queue);
        let overlay = ProfilingOverlay::new(&gpu.device, &gpu.queue, surface.format(), &textures);
        Ok(Self {
            instance,
            gpu,
            surface,
            view,
            textures,
            sprites,
            lines,
            timer,
            overlay,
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

    /// Shows the profiling overlay over the frames, or hides it. With the `profiling` feature: the windowed
    /// runner calls it when the player presses its key.
    #[cfg(feature = "profiling")]
    pub fn toggle_profiling_overlay(&mut self) {
        self.overlay.toggle();
    }

    /// Gives the profiling overlay the `profile` of a frame that lasted `frame`, while it shows. With the
    /// `profiling` feature: the windowed runner calls it after collecting each frame's profile.
    #[cfg(feature = "profiling")]
    pub fn record_frame_profile(&mut self, profile: &FrameProfile, frame: Duration) {
        self.overlay.record(profile, frame);
    }

    /// Draws a frame of `world` and presents it: clears it to [`ClearColor`], then draws the sprites the
    /// presentation prepared (see [`add_render_systems`](crate::add_render_systems)) and the [`DebugLines`]
    /// over them, through the [`Camera`] (each resource's default when the world lacks it). With VSync on,
    /// waits for the display when frames come faster than it shows them.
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
            profile_scope!(ACQUIRE_ZONE);
            self.surface.acquire(&self.instance, &self.gpu.device)?
        };
        let Some(frame) = frame else {
            profile_count!("render.skipped_frames", 1);
            return Ok(());
        };
        self.timer.read_back(&self.gpu.device);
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

    /// Copies what the frame draws from `world` to the GPU: the camera, the new textures, the sprites, the debug
    /// lines, and the profiling overlay if it shows.
    fn prepare(&mut self, world: &World) {
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        let camera = world.resource::<Camera>().copied().unwrap_or_default();
        self.view.write(
            queue,
            &GpuView::of_camera(&camera.view(self.surface.size())),
        );
        if let Some(textures) = world.resource::<Assets<Texture>>() {
            self.textures.update(device, queue, textures);
        }
        let empty = SpriteList::default();
        let sprites = world.resource::<SpriteList>().unwrap_or(&empty);
        self.sprites.prepare(device, queue, sprites);
        let vertices = world
            .resource::<DebugLines>()
            .map_or(&[][..], DebugLines::vertices);
        self.lines.prepare(device, queue, vertices);
        self.overlay.prepare(device, queue, self.surface.size());
    }

    /// Records the frame's GPU work into `frame` and submits it: the main pass, then the profiling overlay's if it
    /// shows.
    fn submit(&mut self, frame: &SurfaceTexture, clear_color: ClearColor) {
        profile_scope!("render.submit");
        let view = frame.texture.create_view(&TextureViewDescriptor::default());
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&CommandEncoderDescriptor {
                label: Some("render.frame"),
            });
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some(MAIN_PASS),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(clear_color.0.to_wgpu()),
                    store: StoreOp::Store,
                },
            })],
            timestamp_writes: self.timer.pass(MAIN_PASS),
            ..RenderPassDescriptor::default()
        });
        let sprite_draws = self.sprites.draw(&mut pass, &self.view, &self.textures);
        let line_draws = u32::from(self.lines.draw(&mut pass, &self.view));
        drop(pass);
        let overlay_draws = self.overlay.draw(&mut encoder, &view, &mut self.timer);
        profile_set!(
            "render.draw_calls",
            u64::from(sprite_draws + line_draws + overlay_draws)
        );
        self.timer.resolve(&mut encoder);
        self.gpu.queue.submit([encoder.finish()]);
    }
}
