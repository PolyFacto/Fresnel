//! The renderer: draws each frame of the game into the window.

use std::sync::Arc;
#[cfg(feature = "profiling")]
use std::time::Duration;

use fresnel_assets::Assets;
#[cfg(feature = "dev")]
use fresnel_core::info;
use fresnel_core::math::{UVec2, Vec3};
#[cfg(feature = "profiling")]
use fresnel_core::profile::FrameProfile;
use fresnel_core::{profile_count, profile_scope, profile_set};
use fresnel_ecs::World;
use wgpu::rwh::{HasDisplayHandle, HasWindowHandle};
use wgpu::{
    CommandEncoder, CommandEncoderDescriptor, Instance, RenderPassDescriptor, TextureView,
    TextureViewDescriptor,
};

use crate::adapter::{backends_from_env, choose_adapter, create_instance};
use crate::ambient_light::AmbientVolumes;
use crate::anti_aliasing::AntiAliasing;
use crate::anti_aliasing_pass::AntiAliasingPass;
use crate::bloom::Bloom;
use crate::bloom_pass::BloomPass;
use crate::camera::{Camera, CameraAxes, CameraView};
use crate::clear_color::ClearColor;
use crate::debug_lines::DebugLines;
use crate::decal_list::DecalList;
use crate::decal_pass::DecalPass;
use crate::error::Error;
use crate::film_grain::FilmGrain;
use crate::fog::FogVolumes;
#[cfg(feature = "dev")]
use crate::frame_capture::FrameCapture;
use crate::gbuffer::GBuffer;
use crate::gpu::Gpu;
use crate::gpu_ambient::GpuAmbientBuffer;
use crate::gpu_fog::GpuFogBuffer;
use crate::gpu_lights::{GpuLights, LightFrame};
use crate::gpu_pages::GpuPages;
use crate::gpu_textures::GpuTextures;
use crate::gpu_timer::GpuTimer;
use crate::grid_pass::{GridPass, SceneGrid};
use crate::light_culling_pass::LightCullingPass;
use crate::light_list::LightList;
use crate::lighting_pass::{LightingPass, LightingReads};
use crate::line_pass::LinePass;
use crate::mesh_casters::MeshCasters;
use crate::mipmap_bias::MipmapBias;
use crate::output_pass::{DebugView, OutputPass, OutputReads, OutputTarget};
use crate::picking::{ScenePicking, SceneSelection};
use crate::post_process::FramePostProcess;
use crate::profiling_overlay::ProfilingOverlay;
use crate::quality::RenderQuality;
use crate::reflection_pass::{ReflectionFrame, ReflectionPass};
use crate::reflections::{ReflectionQuality, Reflections};
use crate::screen_pass::begin_screen_pass;
use crate::screen_text::{ScreenText, TextLayer};
use crate::shadow_markers::mark_shadow_casters;
use crate::shadow_pass::{ShadowFrame, ShadowPass};
use crate::shadows::{ShadowQuality, Shadows};
use crate::shows_through_pass::ShowsThroughPass;
use crate::sprite_list::SpriteList;
use crate::sprite_pass::{FrameSprites, SpritePass};
use crate::sprite_sheet::SpriteSheets;
use crate::surface::{WindowSurface, WindowTarget, create_surface};
use crate::taa_pass::TaaPass;
use crate::texture::Texture;
use crate::tonemapping::Tonemapping;
use crate::ui::{ScenePanel, UiFrame};
use crate::ui_pass::UiPass;
use crate::view_uniform::{GpuView, ViewUniform, view_uniform};
#[cfg(feature = "dev")]
use crate::volume_lines::VolumeLines;
use crate::volumetric_fog_pass::{FogGridFrame, FogInputs, VolumetricFogPass};

/// The render pass filling the G-buffer with the world's sprites. Also its name in the GPU timings.
const GBUFFER_PASS: &str = "render.gbuffer";
/// The render pass lighting the G-buffer into the light buffer. Also its name in the GPU timings.
const LIGHTING_PASS: &str = "render.lighting";
/// The render pass making the frame's image from the light buffer, then, unless the edge anti-aliasing smooths it,
/// drawing the debug lines over it. Also its name in the GPU timings.
const OUTPUT_PASS: &str = "render.output";

/// The zone acquiring the frame's image, which waits for the display with VSync on.
pub(crate) const ACQUIRE_ZONE: &str = "render.acquire";

/// Draws the game into a window, through the GPU it chose for it.
///
/// The windowed runner of `fresnel_platform` creates it with the window, keeps it the window's size, and calls
/// [`render`](Self::render) after the presentation of each visible frame. Games do not call it: they describe
/// what to draw through components ([`Sprite`](crate::Sprite)) and resources ([`ClearColor`], [`Camera`],
/// [`Bloom`], [`MipmapBias`], [`Assets<Texture>`](fresnel_assets::Assets), [`DebugLines`], [`ScreenText`]), and
/// what it may cost
/// through the player's [`RenderQuality`].
pub struct Renderer {
    instance: Instance,
    gpu: Gpu,
    surface: WindowSurface,
    view: ViewUniform,
    textures: GpuTextures,
    pages: GpuPages,
    gbuffer: GBuffer,
    sprites: SpritePass,
    decals: DecalPass,
    lights: GpuLights,
    fog: GpuFogBuffer,
    ambient: GpuAmbientBuffer,
    culling: LightCullingPass,
    shadows: ShadowPass,
    volumetric_fog: VolumetricFogPass,
    reflections: ReflectionPass,
    lighting: LightingPass,
    taa: TaaPass,
    bloom: BloomPass,
    output: OutputPass,
    film_grain: FilmGrain,
    anti_aliasing: AntiAliasingPass,
    shows_through: ShowsThroughPass,
    lines: LinePass,
    /// The world's debug lines and the shadows debug view's markers, kept from frame to frame.
    marked_lines: DebugLines,
    timer: GpuTimer,
    text: TextLayer,
    overlay: ProfilingOverlay,
    /// The painter of an interface's triangles, made when one is first drawn ([`render_ui`](Self::render_ui)).
    ui: Option<UiPass>,
    /// The picking layers, the outline and the picks of an editor's scene view, made when one is first drawn
    /// ([`render_ui`](Self::render_ui)).
    picking: Option<ScenePicking>,
    /// The grid of an editor's scene view, made when one is first drawn ([`render_ui`](Self::render_ui)).
    grid: Option<GridPass>,
    /// The frame captured, asked for and on its way back.
    #[cfg(feature = "dev")]
    capture: FrameCapture,
}

/// Opens the GPU that presents to `window` and the window's surface, of `size` physical pixels.
fn open_window(
    window: Arc<dyn WindowTarget>,
    size: (u32, u32),
    is_vsync_enabled: bool,
) -> Result<(wgpu::Instance, Gpu, WindowSurface), Error> {
    let backends = backends_from_env()?;
    let instance = create_instance(backends);
    let surface = create_surface(&instance, &window)?;
    let gpu = Gpu::open(choose_adapter(&instance, backends, &surface)?)?;
    let surface = WindowSurface::new(window, surface, &gpu, size, is_vsync_enabled)?;
    Ok((instance, gpu, surface))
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
        let (instance, gpu, surface) =
            open_window(Arc::new(window), (width, height), is_vsync_enabled)?;
        let view = view_uniform(&gpu.device);
        let textures = GpuTextures::new(&gpu.device, &gpu.queue);
        let pages = GpuPages::new(&gpu.device);
        let gbuffer = GBuffer::new(&gpu.device, surface.size());
        let sprites = SpritePass::new(&gpu.device, &view, &textures, &pages);
        let decals = DecalPass::new(&gpu.device, &view, &pages);
        let lights = GpuLights::new(&gpu.device, gbuffer.size());
        let shadows = ShadowPass::new(&gpu.device, &view, &gbuffer, &textures, &pages);
        let fog = GpuFogBuffer::new(&gpu.device, &gpu.queue);
        let ambient = GpuAmbientBuffer::new(&gpu.device);
        let volumetric_fog = VolumetricFogPass::new(
            &gpu.device,
            (&view, &gbuffer),
            shadows.maps_layout(),
            &FogInputs {
                lights: &lights,
                fog: &fog,
                ambient: &ambient,
                shadows: &shadows,
            },
        );
        let culling =
            LightCullingPass::new(&gpu.device, (&view, &gbuffer), &lights, &volumetric_fog);
        let reflections = ReflectionPass::new(&gpu.device, &view, &gbuffer);
        let lighting = LightingPass::new(
            &gpu.device,
            &gpu.queue,
            (&view, &gbuffer),
            &LightingReads {
                lights: &lights,
                ambient: &ambient,
                fog: &fog,
                grid: &volumetric_fog,
                reflections: reflections.gathered(),
            },
            shadows.mask_layout(),
        );
        let taa = TaaPass::new(&gpu.device, &gbuffer);
        let bloom = BloomPass::new(&gpu.device, &gpu.queue, lighting.target(), gbuffer.size());
        let film_grain = FilmGrain::new(&gpu.device);
        let output = OutputPass::new(
            &gpu.device,
            surface.format(),
            &OutputReads {
                light_buffer: lighting.target(),
                lights: &lights,
                bloom: &bloom,
                reflections: reflections.gathered(),
            },
            (&gbuffer, shadows.mask_layout()),
            &film_grain,
        );
        let anti_aliasing =
            AntiAliasingPass::new(&gpu.device, &gpu.queue, surface.format(), &film_grain);
        let shows_through =
            ShowsThroughPass::new(&gpu.device, (&view, &textures, &pages), surface.format());
        let lines = LinePass::new(&gpu.device, surface.format(), &view);
        let timer = GpuTimer::new(&gpu.device, &gpu.queue);
        let text = TextLayer::new(&gpu.device, &gpu.queue, surface.format(), &textures);
        let overlay = ProfilingOverlay::new(&gpu.device, &gpu.queue, surface.format(), &textures);
        Ok(Self {
            ui: None,
            picking: None,
            grid: None,
            #[cfg(feature = "dev")]
            capture: FrameCapture::default(),
            instance,
            gpu,
            surface,
            view,
            textures,
            pages,
            gbuffer,
            sprites,
            decals,
            lights,
            culling,
            shadows,
            fog,
            ambient,
            volumetric_fog,
            reflections,
            lighting,
            taa,
            bloom,
            output,
            film_grain,
            anti_aliasing,
            shows_through,
            lines,
            marked_lines: DebugLines::new(),
            timer,
            text,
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

    /// Shows the next view of the frame: its picture, the light alone (white base colors, no emission), the shadows,
    /// the volumes, the decals, the lights each tile of the screen pays for, then each layer of the G-buffer in turn (albedo, normals, depth, thickness,
    /// roughness, metallic, ambient occlusion, emission), the bloom alone, the motion of each pixel, then the picture again;
    /// logs it. With the `dev` feature: the windowed runner calls it when the developer presses its key.
    #[cfg(feature = "dev")]
    pub fn show_next_debug_view(&mut self) {
        self.set_debug_view(self.debug_view().next());
    }

    /// Shows `view` instead of the picture from the next frame on, or the picture again; logs it. With the `dev`
    /// feature: an editor's menu chooses it.
    #[cfg(feature = "dev")]
    pub fn set_debug_view(&mut self, view: DebugView) {
        self.output.show(view);
        self.lights.show_light_alone(view == DebugView::LightAlone);
        info!("debug view: {}", view.name());
    }

    /// Asks for the next frame drawn into the window to be copied back, as the player sees it: the picture or the
    /// debug view, with what is drawn over it (debug lines, screen text, the profiling overlay). It comes back a few
    /// frames later, through [`take_captured_frame`](Self::take_captured_frame). Where the GPU cannot copy the
    /// window's images, a warning says so and none comes back. With the `dev` feature: demos compare their frames
    /// with references.
    #[cfg(feature = "dev")]
    pub fn capture_next_frame(&mut self) {
        if self.surface.can_be_copied() {
            self.capture.ask();
        } else {
            fresnel_core::warn!("frame capture: this GPU cannot copy the window's images");
        }
    }

    /// The frame captured last ([`capture_next_frame`](Self::capture_next_frame)), once the GPU has sent it back:
    /// once, 8-bit sRGB, opaque, the window's size. [`Texture::encode_png`] writes it.
    #[cfg(feature = "dev")]
    pub fn take_captured_frame(&mut self) -> Option<Texture> {
        self.capture.take()
    }

    /// What the frames show: the picture, or a debug view.
    #[must_use]
    pub fn debug_view(&self) -> DebugView {
        self.output.shown()
    }

    /// The share of the frame, from 0 to 1, where more than [`MAX_SHADOWED_LIGHTS`](crate::MAX_SHADOWED_LIGHTS)
    /// lights casting shadows meet, enough that the faintest there, left without their shadows, show it: a fault of
    /// the level (ADR 0083), which the editor warns of and the [`DebugView::Shadows`] view stripes in red. Known a few
    /// frames late; 0 while the shadows are off.
    #[must_use]
    pub fn crowded_shadows(&self) -> f32 {
        self.shadows.crowded_share()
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

    /// Draws a frame of `world` and presents it: fills the G-buffer with the sprites the presentation prepared
    /// (see [`add_render_systems`](crate::add_render_systems)), lays the decals on it, lists the lights reaching each tile of the screen
    /// within the limits of the [`RenderQuality`], lights it with them under the [`FramePostProcess`]' exposure,
    /// the [`ClearColor`] where nothing was drawn, blends it with the previous frames if its [`AntiAliasing`] says
    /// to, blooms it as [`Bloom`], the frame and the quality say, grades it as the frame says, makes the image from it
    /// through the [`Tonemapping`], grains it, smooths its edges as the anti-aliasing says, then draws the [`DebugLines`] over it, through the [`Camera`], then the [`ScreenText`]
    /// (each resource's default when the world lacks it).
    /// With VSync on, waits for the display when frames come faster than it shows them.
    ///
    /// The frame is skipped, without error, when there is nothing to draw into: the window has no area, the
    /// display is not ready, or the surface had to be configured again.
    ///
    /// # Errors
    ///
    /// - [`Error::DeviceLost`] if the GPU stopped working: nothing more can be drawn.
    /// - [`Error::Surface`] if the window's surface was lost and cannot be created again.
    pub fn render(&mut self, world: &World) -> Result<(), Error> {
        let camera = world.resource::<Camera>().copied().unwrap_or_default();
        self.render_frame(|renderer, encoder, target| {
            let scene = ScenePanel {
                camera,
                size: renderer.surface.size(),
            };
            renderer.draw_scene(world, (scene, None), encoder, target)
        })
    }

    /// Draws a frame of an interface and presents it: the scene of `world` first, if the interface shows it,
    /// through the `scene` panel's camera into an image of the panel's size (as [`render`](Self::render) draws
    /// into the window, but through that camera), with the grid `selection` asks for and the outline of the entities
    /// it selects over it, then the triangles of `ui` over the cleared window, which may show that image
    /// ([`UiTexture::Scene`](crate::UiTexture::Scene)). If `selection` picks an area of the panel, the entities
    /// showing there come back a few frames later ([`take_picked`](Self::take_picked)).
    ///
    /// The images `ui` sets and frees are applied even when the frame is skipped: none of its changes is lost.
    ///
    /// # Errors
    ///
    /// As [`render`](Self::render).
    pub fn render_ui(
        &mut self,
        world: &World,
        scene: Option<ScenePanel>,
        selection: &SceneSelection<'_>,
        ui: &UiFrame,
    ) -> Result<(), Error> {
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        // Out of the renderer while it draws, which borrows the renderer whole.
        let mut ui_pass = self
            .ui
            .take()
            .unwrap_or_else(|| UiPass::new(device, self.surface.format(), &self.textures));
        let mut picking = self.picking.take().unwrap_or_else(|| {
            ScenePicking::new(
                device,
                &self.view,
                (&self.textures, &self.pages),
                self.surface.format(),
            )
        });
        ui_pass.update_images(device, queue, ui);
        let result = self.render_frame(|renderer, encoder, target| {
            picking.receive();
            let scene_draws = scene.map_or(0, |scene| {
                let image = ui_pass
                    .scene_target(&renderer.gpu.device, scene.size)
                    .clone();
                let draws = renderer.draw_scene(world, (scene, selection.grid), encoder, &image);
                draws
                    + renderer.mark_scene(world, (scene, selection), &mut picking, encoder, &image)
            });
            let size = renderer.surface.size();
            ui_pass.prepare(&renderer.gpu.device, &renderer.gpu.queue, ui, size);
            scene_draws
                + ui_pass.draw(
                    encoder,
                    (target, size),
                    ui,
                    &renderer.textures,
                    &mut renderer.timer,
                )
        });
        ui_pass.free_images(ui);
        self.ui = Some(ui_pass);
        self.picking = Some(picking);
        result
    }

    /// The indices ([`Entity::index`](fresnel_ecs::Entity::index)) of the entities showing in the area of the
    /// scene panel the latest pick asked for ([`SceneSelection::pick`]), sorted, once the GPU has sent them back: a
    /// few frames after the pick, once. A pick asked for before the previous one came back replaces it. What shows
    /// is what the sprites cover, through their transparency, the nearest at each pixel.
    pub fn take_picked(&mut self) -> Option<Vec<u32>> {
        self.picking.as_mut().and_then(ScenePicking::take_picked)
    }

    /// The largest side of an image, in pixels, this GPU holds: what an interface may give.
    #[must_use]
    pub fn max_image_side(&self) -> u32 {
        self.gpu.device.limits().max_texture_dimension_2d
    }

    /// Acquires the window's next image, records the frame's GPU work into it with `record`, which returns its
    /// draw calls, submits it and presents the image. The frame is skipped when there is no image to draw into.
    fn render_frame(
        &mut self,
        record: impl FnOnce(&mut Self, &mut CommandEncoder, &TextureView) -> u32,
    ) -> Result<(), Error> {
        self.gpu.check()?;
        let frame = {
            profile_scope!(ACQUIRE_ZONE);
            self.surface.acquire(&self.instance, &self.gpu.device)?
        };
        let Some(frame) = frame else {
            profile_count!("render.skipped_frames", 1);
            return Ok(());
        };
        self.gpu.poll();
        #[cfg(feature = "dev")]
        self.capture.receive();
        self.timer.read_back();
        self.culling.read_back(self.lights.max_lights_per_tile());
        self.shadows.read_back();
        {
            profile_scope!("render.submit");
            let target = frame.texture.create_view(&TextureViewDescriptor::default());
            let mut encoder = self
                .gpu
                .device
                .create_command_encoder(&CommandEncoderDescriptor {
                    label: Some("render.frame"),
                });
            let draws = record(self, &mut encoder, &target);
            #[cfg(feature = "dev")]
            self.capture.send(
                &self.gpu.device,
                &mut encoder,
                &frame.texture,
                self.surface.format(),
            );
            profile_set!("render.draw_calls", u64::from(draws));
            self.timer.resolve(&mut encoder);
            self.gpu.queue.submit([encoder.finish()]);
        }
        {
            profile_scope!("render.present");
            self.gpu.queue.present(frame);
        }
        self.surface.after_present(&self.gpu.device);
        Ok(())
    }

    /// Prepares and records with `picking` what `selection` asks of the scene of `world`, drawn as the `scene` panel
    /// sees it into `image`: the outline over it, the pick. Returns the draw calls.
    fn mark_scene(
        &mut self,
        world: &World,
        (scene, selection): (ScenePanel, &SceneSelection<'_>),
        picking: &mut ScenePicking,
        encoder: &mut CommandEncoder,
        image: &TextureView,
    ) -> u32 {
        let empty = SpriteList::default();
        let sprites = world.resource::<SpriteList>().unwrap_or(&empty);
        let device = &self.gpu.device;
        picking.prepare((device, &self.gpu.queue), sprites, scene.size, selection);
        picking.record(
            encoder,
            &mut self.timer,
            (
                &FrameSprites {
                    sprites: &self.sprites,
                    textures: &self.textures,
                    pages: &self.pages,
                },
                &self.view,
            ),
            (device, image),
        )
    }

    /// Prepares and records the scene of `world` as the `scene` panel sees it, into `target`, of the panel's size,
    /// with `grid` on it if given; returns the draw calls.
    fn draw_scene(
        &mut self,
        world: &World,
        (scene, grid): (ScenePanel, Option<SceneGrid>),
        encoder: &mut CommandEncoder,
        target: &TextureView,
    ) -> u32 {
        self.prepare(world, scene);
        self.record(encoder, target, grid)
    }

    /// Copies what the frame draws from `world` to the GPU: the camera, the new textures and pages, the sprites,
    /// the decals, the lights, the bloom's and the output's settings, the debug lines, the screen text, and the profiling
    /// overlay if it shows.
    /// Follows the `scene`'s size and the [`RenderQuality`] with the G-buffer, the light buffer, the bloom's levels,
    /// the tiles of the light culling, the reflections' images and the anti-aliasing's textures.
    fn prepare(&mut self, world: &World, scene: ScenePanel) {
        let is_resized = self.follow_size(scene.size);
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        let camera = scene.camera;
        let camera_view = camera.view(scene.size);
        let mipmap_bias = world.resource::<MipmapBias>().copied().unwrap_or_default();
        let quality = world
            .resource::<RenderQuality>()
            .copied()
            .unwrap_or_default();
        let anti_aliasing = quality.anti_aliasing;
        let temporal = self.taa.prepare(
            device,
            queue,
            anti_aliasing == AntiAliasing::Taa,
            self.gbuffer.size(),
            &camera_view,
        );
        self.view.write(
            queue,
            &GpuView::of_camera(&camera_view, mipmap_bias, &temporal),
        );
        let post_process = world
            .resource::<FramePostProcess>()
            .copied()
            .unwrap_or_default();
        let clear_color = world.resource::<ClearColor>().copied().unwrap_or_default();
        let no_lights = LightList::default();
        let are_lights_remade = self.lights.prepare(
            device,
            queue,
            &LightFrame {
                lights: world.resource::<LightList>().unwrap_or(&no_lights),
                culling: quality.light_culling,
                camera: &camera_view,
                size: self.gbuffer.size(),
                exposure: post_process.exposure(),
                clear_color,
                casts_shadows: quality.shadows.is_some(),
            },
        );
        self.prepare_shadows(world, quality.shadows, &camera_view);
        let no_fog = FogVolumes::default();
        let fog = world.resource::<FogVolumes>().unwrap_or(&no_fog);
        self.fog.prepare(&self.gpu.queue, fog, &camera_view);
        let no_ambient = AmbientVolumes::default();
        let ambient = world.resource::<AmbientVolumes>().unwrap_or(&no_ambient);
        self.ambient.prepare(&self.gpu.queue, ambient, &camera_view);
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        let is_grid_remade = self.volumetric_fog.prepare(
            device,
            queue,
            &FogGridFrame {
                quality: quality.volumetric_fog,
                camera: &camera_view,
                exposure: post_process.exposure().scale(),
                max_lights_per_tile: self.lights.max_lights_per_tile(),
                has_fog: self.fog.has_volumes(),
            },
        );
        let are_reflections_remade =
            self.prepare_reflections(world, quality.reflections, (&camera_view, &post_process));
        if are_lights_remade || is_grid_remade || are_reflections_remade {
            self.bind_lights();
        }
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        let is_bloom_remade = self.bloom.prepare(
            device,
            queue,
            self.lighting.target(),
            self.gbuffer.size(),
            (
                world.resource::<Bloom>().copied().unwrap_or_default(),
                post_process.bloom_intensity,
                quality.bloom,
            ),
            is_resized,
        );
        if is_resized || are_lights_remade || is_bloom_remade || are_reflections_remade {
            self.output.bind(
                device,
                &OutputReads {
                    light_buffer: self.lighting.target(),
                    lights: &self.lights,
                    bloom: &self.bloom,
                    reflections: self.reflections.gathered(),
                },
            );
        }
        self.prepare_output(world, (&camera_view, camera.target), &post_process);
        self.anti_aliasing
            .prepare(&self.gpu.device, anti_aliasing, self.gbuffer.size());
        self.prepare_draws(world, (quality, is_resized), &camera_view);
        self.prepare_lines(world, camera_view.axes());
        self.prepare_hud(world, &quality, scene.size);
    }

    /// Gives the passes reading the frame's lights, the volumetric fog's cells and the reflections their buffers and
    /// images, made again.
    fn bind_lights(&mut self) {
        let device = &self.gpu.device;
        self.culling
            .bind(device, &self.lights, &self.volumetric_fog);
        self.volumetric_fog.bind(
            device,
            &FogInputs {
                lights: &self.lights,
                fog: &self.fog,
                ambient: &self.ambient,
                shadows: &self.shadows,
            },
        );
        self.lighting.bind(
            device,
            &LightingReads {
                lights: &self.lights,
                ambient: &self.ambient,
                fog: &self.fog,
                grid: &self.volumetric_fog,
                reflections: self.reflections.gathered(),
            },
        );
    }

    /// Copies what the G-buffer and the passes after it draw from `world` to the GPU: the new textures and pages,
    /// the sprites, the decals as the [`RenderQuality`] wants them, and the sprites showing through, seen through
    /// `camera_view`; `is_resized` when the G-buffer was made again.
    fn prepare_draws(
        &mut self,
        world: &World,
        (quality, is_resized): (RenderQuality, bool),
        camera_view: &CameraView,
    ) {
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        if let Some(textures) = world.resource::<Assets<Texture>>() {
            self.textures.update(device, queue, textures);
        }
        if let Some(sheets) = world.resource::<SpriteSheets>() {
            self.pages.update(device, &self.textures, sheets.pages());
        }
        let empty = SpriteList::default();
        let sprites = world.resource::<SpriteList>().unwrap_or(&empty);
        self.sprites.prepare(device, queue, sprites);
        let no_decals = DecalList::default();
        let decals = world.resource::<DecalList>().unwrap_or(&no_decals);
        self.decals.prepare(
            (device, queue),
            decals,
            (
                quality.decal_relief,
                self.output.shown() == DebugView::Decals,
            ),
            (&self.gbuffer, is_resized),
        );
        self.shows_through
            .prepare((device, queue), (sprites, camera_view), &self.gbuffer);
    }

    /// Copies the output's settings to the GPU: the frame's `post_process` and `world`'s tonemapper, seen through
    /// `camera`, looking at its target; and the grain, over the picture, never over a debug view of what the frame is
    /// made of.
    fn prepare_output(
        &mut self,
        world: &World,
        camera: (&CameraView, Vec3),
        post_process: &FramePostProcess,
    ) {
        let queue = &self.gpu.queue;
        let tonemapping = world.resource::<Tonemapping>().copied().unwrap_or_default();
        self.output
            .prepare(queue, camera, post_process, tonemapping, self.bloom.blend());
        let grain = if self.output.shown().shows_picture() {
            post_process.film_grain
        } else {
            0.0
        };
        self.film_grain.prepare(queue, grain);
    }

    /// Copies what is drawn flat over the frame, of `viewport` pixels, to the GPU: the screen text of `world`, and
    /// the profiling overlay, showing `quality` and the volumes' weights, if it shows.
    fn prepare_hud(&mut self, world: &World, quality: &RenderQuality, viewport: UVec2) {
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        self.text
            .prepare(device, queue, viewport, world.resource::<ScreenText>());
        self.overlay
            .prepare(device, queue, viewport, quality, self.output.shown(), world);
    }

    /// Copies the settings of the shadows of `world`, of `quality`, seen through `camera`, to the GPU, for the lights
    /// the frame's lights gave them.
    fn prepare_shadows(
        &mut self,
        world: &World,
        quality: Option<ShadowQuality>,
        camera: &CameraView,
    ) {
        let no_meshes = MeshCasters::default();
        self.shadows.prepare(
            &self.gpu.device,
            &self.gpu.queue,
            &ShadowFrame {
                quality,
                look: world.resource::<Shadows>().copied().unwrap_or_default(),
                screen: self.gbuffer.size(),
                depth_per_meter: camera.clip_depth_per_meter(),
                slots: self.lights.shadow_slots(),
                meshes: world.resource::<MeshCasters>().unwrap_or(&no_meshes),
            },
        );
    }

    /// Copies the settings of the reflections of `world`, of `quality`, seen through `camera` under the frame's
    /// `post_process`, to the GPU; returns whether the image the lighting and the output read of them is another one.
    fn prepare_reflections(
        &mut self,
        world: &World,
        quality: Option<ReflectionQuality>,
        (camera, post_process): (&CameraView, &FramePostProcess),
    ) -> bool {
        let shadows = world.resource::<Shadows>().copied().unwrap_or_default();
        self.reflections.prepare(
            &self.gpu.device,
            &self.gpu.queue,
            &ReflectionFrame {
                quality,
                look: world.resource::<Reflections>().copied().unwrap_or_default(),
                intensity: post_process.reflection_intensity,
                max_roughness: post_process.reflection_max_roughness,
                thickness_m: shadows.thickness_m,
                screen: self.gbuffer.size(),
                camera,
                exposure: post_process.exposure().scale(),
                light_buffer: self.lighting.target(),
                depth: self.gbuffer.depth(),
            },
        )
    }

    /// Copies the debug lines of `world` to the GPU, with, while the shadows' debug view shows, a circle around each
    /// light casting shadows, facing the camera of `axes`, while the volumes' shows, the volumes' outlines, and while
    /// the decals' shows, their boxes.
    fn prepare_lines(&mut self, world: &World, axes: CameraAxes) {
        let world_lines = world.resource::<DebugLines>();
        let shown = self.output.shown();
        let vertices = if matches!(
            shown,
            DebugView::Shadows | DebugView::Volumes | DebugView::Decals
        ) {
            self.marked_lines.clear();
            if let Some(lines) = world_lines {
                self.marked_lines.extend_from(lines);
            }
            if shown == DebugView::Shadows {
                mark_shadow_casters(&mut self.marked_lines, self.lights.shadow_slots(), axes);
            }
            if shown == DebugView::Decals
                && let Some(decals) = world.resource::<DecalList>()
            {
                decals.mark(&mut self.marked_lines);
            }
            #[cfg(feature = "dev")]
            if shown == DebugView::Volumes
                && let Some(volumes) = world.resource::<VolumeLines>()
            {
                self.marked_lines.extend_from(&volumes.0);
            }
            self.marked_lines.vertices()
        } else {
            world_lines.map_or(&[][..], DebugLines::vertices)
        };
        self.lines
            .prepare(&self.gpu.device, &self.gpu.queue, vertices);
    }

    /// Makes the G-buffer and the light buffer again when the scene is drawn at another `size` than the previous
    /// frame; returns whether it did.
    fn follow_size(&mut self, size: UVec2) -> bool {
        let device = &self.gpu.device;
        let size = size.max(UVec2::ONE);
        if size == self.gbuffer.size() {
            return false;
        }
        self.gbuffer.resize(device, size);
        self.lighting.resize(device, size);
        true
    }

    /// Records the scene's GPU work into `encoder`, drawing into `target`: the G-buffer's pass, the decals', the mask of what
    /// shows through if anything does, the light culling's, the shadows', the volumetric fog's, the reflections', the lighting's, the temporal
    /// anti-aliasing's, the bloom's, the output's, the edge anti-aliasing's, `grid`'s if given, the silhouettes of
    /// what shows through, the screen text's if there is any, then the profiling overlay's if it shows; returns
    /// their draw calls.
    fn record(
        &mut self,
        encoder: &mut CommandEncoder,
        target: &TextureView,
        grid: Option<SceneGrid>,
    ) -> u32 {
        let sprite_draws = self.fill_gbuffer(encoder);
        let decal_draws = self.decals.record(
            (encoder, &mut self.timer),
            (&self.view, &self.pages),
            &self.gbuffer,
        );
        let mask_draws = self.shows_through.record_mask(
            encoder,
            &mut self.timer,
            (
                &FrameSprites {
                    sprites: &self.sprites,
                    textures: &self.textures,
                    pages: &self.pages,
                },
                &self.view,
            ),
        );
        self.culling.record(
            encoder,
            &mut self.timer,
            (&self.view, &self.gbuffer),
            (&self.lights, &self.volumetric_fog),
        );
        let shadow_draws = self.shadows.record(
            encoder,
            &mut self.timer,
            &self.view,
            &self.gbuffer,
            &FrameSprites {
                sprites: &self.sprites,
                textures: &self.textures,
                pages: &self.pages,
            },
        );
        self.volumetric_fog.record(
            encoder,
            &mut self.timer,
            (&self.view, &self.gbuffer),
            self.shadows.maps_group(),
        );
        let reflection_draws =
            self.reflections
                .record(encoder, &mut self.timer, (&self.view, &self.gbuffer));
        let lighting_draws = self.light(encoder);
        let taa_draws = self.taa.record(
            encoder,
            &mut self.timer,
            self.lighting.target(),
            &self.gbuffer,
        );
        let bloom_draws = self.bloom.record(encoder, &mut self.timer);
        let output_draws = self.draw_image(encoder, target);
        let grid_draws = grid.map_or(0, |grid| self.draw_grid(encoder, grid, target));
        let silhouette_draws = self.shows_through.record_silhouettes(
            encoder,
            &mut self.timer,
            (&self.gpu.device, target),
        );
        let text_draws = self.text.draw(encoder, target, &mut self.timer);
        let overlay_draws = self.overlay.draw(encoder, target, &mut self.timer);
        sprite_draws
            + decal_draws
            + mask_draws
            + shadow_draws
            + reflection_draws
            + lighting_draws
            + taa_draws
            + bloom_draws
            + output_draws
            + grid_draws
            + silhouette_draws
            + text_draws
            + overlay_draws
    }

    /// Records the pass blending `grid` over `target`, made the first time; returns its draw calls.
    fn draw_grid(
        &mut self,
        encoder: &mut CommandEncoder,
        grid: SceneGrid,
        target: &TextureView,
    ) -> u32 {
        let device = &self.gpu.device;
        let format = self.surface.format();
        let pass = self
            .grid
            .get_or_insert_with(|| GridPass::new(device, (&self.view, &self.gbuffer), format));
        pass.record(
            (encoder, &mut self.timer, &self.gpu.queue),
            (&self.view, &self.gbuffer),
            grid,
            target,
        )
    }

    /// Records the pass filling the G-buffer with the frame's sprites; returns its draw calls.
    fn fill_gbuffer(&mut self, encoder: &mut CommandEncoder) -> u32 {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some(GBUFFER_PASS),
            color_attachments: &self.gbuffer.color_attachments(),
            depth_stencil_attachment: Some(self.gbuffer.depth_attachment()),
            timestamp_writes: self.timer.pass(GBUFFER_PASS),
            ..RenderPassDescriptor::default()
        });
        FrameSprites {
            sprites: &self.sprites,
            textures: &self.textures,
            pages: &self.pages,
        }
        .draw(&mut pass, self.sprites.gbuffer_pipelines(), &self.view)
    }

    /// Records the pass lighting the G-buffer into the light buffer, or into the temporal anti-aliasing's image
    /// for it to blend into the light buffer; returns its draw calls.
    fn light(&mut self, encoder: &mut CommandEncoder) -> u32 {
        let target = self.taa.lit_image().unwrap_or(self.lighting.target());
        let mut pass = begin_screen_pass(
            encoder,
            LIGHTING_PASS,
            target,
            self.timer.pass(LIGHTING_PASS),
        );
        self.lighting.draw(
            &mut pass,
            (&self.view, &self.gbuffer),
            self.shadows.mask_group(),
            self.lights.has_area_lights(),
        );
        1
    }

    /// Records the passes making the frame's image into `target` from the light buffer, smoothing its edges as the
    /// anti-aliasing says, then drawing the debug lines over it; returns their draw calls.
    fn draw_image(&mut self, encoder: &mut CommandEncoder, target: &TextureView) -> u32 {
        let Some(image) = self.anti_aliasing.image() else {
            let mut pass =
                begin_screen_pass(encoder, OUTPUT_PASS, target, self.timer.pass(OUTPUT_PASS));
            self.output.draw(
                &mut pass,
                (&self.gbuffer, self.shadows.mask_group()),
                &self.film_grain,
                OutputTarget::Surface,
            );
            return 1 + u32::from(self.lines.draw(&mut pass, &self.view));
        };
        {
            let mut pass =
                begin_screen_pass(encoder, OUTPUT_PASS, image, self.timer.pass(OUTPUT_PASS));
            self.output.draw(
                &mut pass,
                (&self.gbuffer, self.shadows.mask_group()),
                &self.film_grain,
                OutputTarget::EncodedImage,
            );
        }
        let (mut pass, smoothing_draws) = self
            .anti_aliasing
            .record(encoder, &mut self.timer, (target, &self.film_grain))
            .expect("the anti-aliasing smooths the image it gives");
        1 + smoothing_draws + u32::from(self.lines.draw(&mut pass, &self.view))
    }
}
