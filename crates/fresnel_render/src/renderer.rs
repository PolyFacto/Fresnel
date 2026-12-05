//! The renderer: draws the sprites of a world, and lines over them, into a window.

use fresnel_assets::Assets;
use fresnel_ecs::World;
use fresnel_platform::Window;

use crate::lines::LinePass;
use crate::pass::SpritePass;
use crate::{Line, RenderConfig, RenderError, raw};

/// How many frames the CPU may prepare ahead of the GPU: the usual trade between a steady frame
/// rate and the latency of the input.
const FRAMES_IN_FLIGHT: u32 = 2;

/// Draws the sprites of a world through its camera, into a window, with wgpu.
///
/// A game creates one renderer for its window, on the main thread, and keeps it until it closes
/// the window: the renderer borrows the window, which therefore outlives it, and stays on the
/// main thread with it. Each frame, after [`Assets::update`] and the frame schedule, the game
/// calls [`render`](Self::render).
pub struct Renderer<'window> {
    window: &'window Window,
    instance: wgpu::Instance,
    surface: wgpu::Surface<'window>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface_config: wgpu::SurfaceConfiguration,
    sprites: SpritePass,
    lines: LinePass,
    /// Whether the surface could not be created again after it was lost, so that it is logged
    /// once.
    surface_lost_logged: bool,
}

impl<'window> Renderer<'window> {
    /// Starts the renderer, which draws into `window` the art set up by `config`.
    ///
    /// It picks the most powerful GPU that can draw into the window. The environment variables
    /// of wgpu choose another one: `WGPU_BACKEND=vulkan` or `WGPU_BACKEND=dx12` for the API,
    /// `WGPU_ADAPTER_NAME` for the GPU, `WGPU_POWER_PREF=low` for the integrated GPU.
    ///
    /// # Errors
    ///
    /// Returns an error if the window has no native handle, if no GPU can draw into it, or if
    /// the GPU refuses to open a device.
    ///
    /// # Panics
    ///
    /// Panics if the reference resolution of `config` is empty.
    pub fn new(window: &'window Window, config: RenderConfig) -> Result<Self, RenderError> {
        fresnel_profile::zone!("start renderer");
        let instance = new_instance();
        let surface = raw::create_surface(&instance, window)?;
        let adapter =
            pollster::block_on(
                instance.request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::from_env()
                        .unwrap_or(wgpu::PowerPreference::HighPerformance),
                    force_fallback_adapter: false,
                    compatible_surface: Some(&surface),
                    ..wgpu::RequestAdapterOptions::default()
                }),
            )?;
        let info = adapter.get_info();
        fresnel_log::info!(
            "drawing with {} ({:?}, {:?}, driver {} {})",
            info.name,
            info.backend,
            info.device_type,
            info.driver,
            info.driver_info
        );
        // The default limits, except the size of the textures: as large as the GPU allows, for
        // the window as for the images.
        let limits = wgpu::Limits {
            max_texture_dimension_2d: adapter.limits().max_texture_dimension_2d,
            ..wgpu::Limits::default()
        };
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("fresnel_render"),
                required_limits: limits,
                ..wgpu::DeviceDescriptor::default()
            }))?;

        let capabilities = surface.get_capabilities(&adapter);
        // The sprites are blended in linear colours, which an sRGB target turns back into the
        // colours of the screen.
        let format = capabilities
            .formats
            .iter()
            .copied()
            .find(wgpu::TextureFormat::has_srgb_suffix)
            .ok_or(RenderError::UnsupportedSurface)?;
        let alpha_mode = *capabilities
            .alpha_modes
            .first()
            .ok_or(RenderError::UnsupportedSurface)?;
        let (width, height) = window.size_in_pixels();
        let surface_config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode: if config.vsync {
                wgpu::PresentMode::AutoVsync
            } else {
                wgpu::PresentMode::AutoNoVsync
            },
            desired_maximum_frame_latency: FRAMES_IN_FLIGHT,
            alpha_mode,
            view_formats: Vec::new(),
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        let projection = config.projection;
        let sprites = SpritePass::new(&device, format, config);
        let lines = LinePass::new(&device, format, projection, sprites.view_layout());
        let renderer = Self {
            window,
            instance,
            surface,
            device,
            queue,
            surface_config,
            sprites,
            lines,
            surface_lost_logged: false,
        };
        renderer.configure();
        Ok(renderer)
    }

    /// Draws the sprites of `world` through its camera, with the images of `assets`, then
    /// `lines` over them, and shows the frame in the window.
    ///
    /// Only the sprites whose image covers part of the screen are drawn. When `world` holds a
    /// [`SpatialIndex`](fresnel_spatial::SpatialIndex), they are found through it, and only the
    /// sprites of the entities that have a [`Position`](fresnel_spatial::Position) are drawn.
    ///
    /// A sprite whose image is not loaded is not drawn; an image reloaded by the last
    /// [`Assets::update`] is drawn in its new version. Without a camera, only the background
    /// is drawn. When the window is minimised, or the frame cannot be shown, nothing is drawn.
    ///
    /// The lines are drawn over the sprites, in their order, without depth (see [`Line`]). A
    /// line with an end that is not finite is not drawn; without a camera, no line is.
    ///
    /// It follows the size of the window: the view keeps the reference resolution scaled to
    /// fit, and shows more of the world in the other dimension.
    pub fn render(&mut self, world: &mut World, assets: &Assets, lines: &[Line]) {
        fresnel_profile::zone!("render");
        // Before any frame is skipped: the next update of the assets forgets the reloads.
        self.sprites.forget_reloaded(assets);
        let size = self.window.size_in_pixels();
        if size != (self.surface_config.width, self.surface_config.height) {
            (self.surface_config.width, self.surface_config.height) = size;
            self.configure();
        }
        if size.0 == 0 || size.1 == 0 {
            return;
        }
        let (frame, suboptimal) = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => (frame, false),
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => (frame, true),
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return;
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.configure();
                return;
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                self.create_surface_again();
                return;
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                fresnel_log::error!("the frame of the window failed validation and was skipped");
                return;
            }
        };
        let target_size = (self.surface_config.width, self.surface_config.height);
        self.sprites
            .prepare(&self.device, &self.queue, world, assets, target_size);
        self.lines.prepare(&self.device, &self.queue, lines);
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        self.sprites.encode(&mut encoder, &view);
        if let Some(camera_view) = self.sprites.view() {
            self.lines.encode(&mut encoder, &view, camera_view);
        }
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
        if suboptimal {
            // The frame was shown all the same; the next one gets a surface that fits again.
            self.configure();
        }
    }

    /// Creates the surface again after the system lost it, so that the next frame draws again.
    fn create_surface_again(&mut self) {
        match raw::create_surface(&self.instance, self.window) {
            Ok(surface) => {
                self.surface = surface;
                self.surface_lost_logged = false;
                self.configure();
            }
            Err(error) if !self.surface_lost_logged => {
                fresnel_log::error!("the window was lost and cannot be drawn into again: {error}");
                self.surface_lost_logged = true;
            }
            Err(_) => {}
        }
    }

    /// Applies the configuration of the surface, unless the window is minimised to an empty
    /// drawable area.
    fn configure(&self) {
        if self.surface_config.width > 0 && self.surface_config.height > 0 {
            self.surface.configure(&self.device, &self.surface_config);
        }
    }
}

/// Creates the instance of wgpu, set up by its environment variables, such as `WGPU_BACKEND`.
///
/// On DirectX 12, the shaders are compiled by FXC, which every Windows ships, unless
/// `WGPU_DX12_COMPILER` chooses another compiler. wgpu would otherwise use the first
/// `dxcompiler.dll` it finds, which may be an old one installed by another program, such as the
/// Vulkan SDK, and lose the device.
pub(crate) fn new_instance() -> wgpu::Instance {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::Fxc;
    wgpu::Instance::new(descriptor.with_env())
}
