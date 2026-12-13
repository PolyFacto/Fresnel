//! The shadows (ADR 0052, ADR 0053, ADR 0054, ADR 0061): after the G-buffer, before the lighting, six passes find
//! how much of each light casting shadows reaches each pixel, at the shadows' resolution (half the screen's, or all
//! of it), one channel per light. Before them, the shadow maps of the meshes casting shadows are drawn again where
//! they changed (`shadow_maps.rs`), which the march reads:
//!
//! 1. `depth`: what the screen shows, at the shadows' resolution: the front and the back of each pixel, in one
//!    texture the march reads once per step, and its normal and motion (`shaders/shadow_depth.wgsl`).
//! 2. `hidden`: the sprites drawn again, keeping at each pixel the nearest surface behind what the screen shows, its
//!    front and its back (`shaders/shadow_hidden.wgsl`).
//! 3. `march`: from each pixel, each light's shadow map, then a way towards the light, read at steps moved by a
//!    noise of the pixel and the frame (`shaders/shadow_march.wgsl`).
//! 4. `temporal`: blended with the history, found through the motion (`shaders/shadow_temporal.wgsl`).
//! 5. and 6. `rows`, `columns`: blurred within the surfaces' edges (`shaders/shadow_blur.wgsl`).
//!
//! The lighting and the output's debug view then bring them to each pixel of the screen, within the edges
//! (`shaders/shadow_mask.wgsl`), through the [`ShadowPass::mask_group`]. Off, no pass runs and the mask holds no
//! shadow.

mod targets;

use std::mem::size_of;
use std::num::NonZeroU64;

use bytemuck::{Pod, Zeroable};
use fresnel_core::math::{UVec2, Vec4};
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Buffer, BufferBindingType,
    BufferDescriptor, BufferUsages, ColorTargetState, CommandEncoder, Device, Queue, RenderPass,
    RenderPipeline, ShaderStages, TextureFormat, TextureSampleType, TextureView,
    TextureViewDimension,
};

use self::targets::Targets;
use crate::gbuffer::{DEPTH_FORMAT, GBUFFER_GROUP, GBuffer, depth_stencil_state};
use crate::gpu_pages::GpuPages;
use crate::gpu_textures::GpuTextures;
use crate::gpu_timer::GpuTimer;
use crate::mesh_casters::MeshCasters;
use crate::render_target::RenderTarget;
use crate::screen_pass::{FRAGMENT_MAIN, ScreenPipeline, draw_screen_triangle};
use crate::shadow_casters::{SHADOW_CHANNELS, ShadowCasters, ShadowLight};
use crate::shadow_maps::ShadowMaps;
use crate::shadows::{ShadowQuality, Shadows};
use crate::sprite_pass::{
    FrameSprites, SpriteEntry, SpritePipelines, SpritePipelinesShape, VERTEX_MAIN,
};
use crate::view_uniform::{ViewUniform, with_view};

/// The passes of the shadows, timed together as one GPU zone.
pub(crate) const SHADOWS_ZONE: &str = "render.shadows";

/// Where the shadows' passes bind their settings and textures (`shaders/shadow_group.wgsl`), after the view and the
/// G-buffer: the settings, then the pass's textures from binding 1.
const SHADOW_GROUP: u32 = GBUFFER_GROUP + 1;
/// Where the march binds the shadow maps (`shaders/shadow_meshes.wgsl`).
const MAPS_GROUP: u32 = SHADOW_GROUP + 1;
/// Binding of the settings, in [`SHADOW_GROUP`] and in the [`ShadowPass::mask_group`].
const SETTINGS_BINDING: u32 = 0;
/// Textures the [`ShadowPass::mask_group`] gives (`shaders/shadow_mask.wgsl`): the smoothed visibility, the front
/// and back.
const MASK_TEXTURES: u32 = 2;

/// The front and the back of what each pixel of the shadows shows, as depth buffer values: 32-bit floats, as fine
/// as the depth buffer.
const DEPTHS: RenderTarget = RenderTarget {
    label: "render.shadows.depths",
    format: TextureFormat::Rg32Float,
};
/// The front and the back of the nearest surface behind what each pixel of the shadows shows, as depth buffer
/// values: [`FAR_DEPTH`](crate::gbuffer::FAR_DEPTH) twice where there is none.
const HIDDEN: RenderTarget = RenderTarget {
    label: "render.shadows.hidden",
    format: DEPTHS.format,
};
/// The depth buffer the `hidden` pass keeps the nearest of the surfaces hidden with.
const HIDDEN_DEPTH: RenderTarget = RenderTarget {
    label: "render.shadows.hidden_depth",
    format: DEPTH_FORMAT,
};
/// The normal and the motion of each pixel of the shadows, as the G-buffer holds them.
const GUIDE: RenderTarget = RenderTarget {
    label: "render.shadows.guide",
    format: TextureFormat::Rgba16Float,
};
/// The visibility of each channel's light: found this frame, blurred along the rows, then along the columns.
const FOUND: RenderTarget = RenderTarget {
    label: "render.shadows.found",
    format: TextureFormat::Rgba8Unorm,
};
const ROWS: RenderTarget = RenderTarget {
    label: "render.shadows.rows",
    format: FOUND.format,
};
const FILTERED: RenderTarget = RenderTarget {
    label: "render.shadows.filtered",
    format: FOUND.format,
};
/// What each pixel of the shadows held: in half floats, which keep the small part of the frame each frame adds,
/// where 8 bits would stop short of it.
const HISTORY: RenderTarget = RenderTarget {
    label: "render.shadows.history",
    format: TextureFormat::Rgba16Float,
};

/// The shaders, each a triangle covering the shadows' images, reading the view, the G-buffer and their textures.
const DEPTH_SHADER: &str = with_view!(
    "shaders/octahedral.wgsl",
    "shaders/screen_triangle.wgsl",
    "shaders/gbuffer.wgsl",
    "shaders/thickness.wgsl",
    "shaders/shadow_settings.wgsl",
    "shaders/shadow_group.wgsl",
    "shaders/shadow_depth.wgsl"
);
/// The sprites' shader, with the `hidden` pass's fragment shaders, reading the settings and the front and back.
const HIDDEN_SHADER: &str = with_view!(
    "shaders/octahedral.wgsl",
    "shaders/thickness.wgsl",
    "shaders/sprites.wgsl",
    "shaders/shadow_settings.wgsl",
    "shaders/shadow_group.wgsl",
    "shaders/shadow_hidden.wgsl"
);
const MARCH_SHADER: &str = with_view!(
    "shaders/octahedral.wgsl",
    "shaders/screen_triangle.wgsl",
    "shaders/gbuffer.wgsl",
    "shaders/shadow_settings.wgsl",
    "shaders/shadow_group.wgsl",
    "shaders/shadow_meshes.wgsl",
    "shaders/shadow_march.wgsl"
);
const TEMPORAL_SHADER: &str = with_view!(
    "shaders/octahedral.wgsl",
    "shaders/screen_triangle.wgsl",
    "shaders/gbuffer.wgsl",
    "shaders/shadow_settings.wgsl",
    "shaders/shadow_group.wgsl",
    "shaders/shadow_temporal.wgsl"
);
const BLUR_SHADER: &str = with_view!(
    "shaders/octahedral.wgsl",
    "shaders/screen_triangle.wgsl",
    "shaders/gbuffer.wgsl",
    "shaders/shadow_settings.wgsl",
    "shaders/shadow_group.wgsl",
    "shaders/shadow_edges.wgsl",
    "shaders/shadow_blur.wgsl"
);

/// What a channel's light is, as the shaders read it (`NO_LIGHT`, `SUN`, `POINT` in
/// `shaders/shadow_settings.wgsl`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LightKind {
    NoLight = 0,
    Sun = 1,
    Point = 2,
}

impl LightKind {
    /// The kind as the settings hold it, in the `w` of a channel's light.
    fn code_f32(self) -> f32 {
        f32::from(self as u8)
    }
}

/// The settings of the shaders (`ShadowSettings` in `shaders/shadow_settings.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
struct GpuShadowSettings {
    /// Per channel: towards the directional light or a point light's position; `w`: a [`LightKind`].
    lights: [Vec4; SHADOW_CHANNELS],
    /// Per channel, meters: how far a pixel looks towards the directional light, or a point light's range.
    reaches: Vec4,
    /// Per channel, how much its light's shadows show (`Channel::strength`).
    strengths: Vec4,
    /// Screen pixels along each side of a pixel of the shadows.
    scale: u32,
    /// Depths read along each way towards a light.
    steps: u32,
    /// The frame's number, for the noise.
    frame: u32,
    /// A bit per channel whose light just took it.
    new_channels: u32,
    /// [`Shadows::thickness_m`].
    thickness_m: f32,
    /// 1 when the history holds the previous frame.
    has_history: u32,
    /// How much the depth buffer's value grows per meter along the view.
    depth_per_meter: f32,
    /// Rounds the size up to a multiple of 16 bytes, as uniform buffers need.
    padding: u32,
}

/// Bytes of the settings in their buffer.
const SETTINGS_SIZE: u64 = size_of::<GpuShadowSettings>() as u64;

/// What one of the shadows' passes is: its pipeline, and how its shader declares its settings and textures.
struct Stage {
    pipeline: RenderPipeline,
    layout: BindGroupLayout,
    /// Whether it reads the shadow maps, in [`MAPS_GROUP`].
    reads_maps: bool,
}

/// What a [`Stage`] is made of.
struct StageShape<'a> {
    label: &'a str,
    shader: &'a str,
    fragment: &'a str,
    /// Textures it reads, bound from binding 1 on.
    textures: u32,
    /// The formats of the images it draws into.
    formats: &'a [TextureFormat],
    /// How it declares the shadow maps, if it reads them.
    maps: Option<&'a BindGroupLayout>,
}

impl Stage {
    /// The pass of `shape`, reading `view` and `gbuffer`.
    fn new(device: &Device, view: &ViewUniform, gbuffer: &GBuffer, shape: &StageShape<'_>) -> Self {
        let layout = create_layout(device, shape.label, shape.textures);
        let mut bind_groups = vec![view.layout(), gbuffer.layout(), &layout];
        bind_groups.extend(shape.maps);
        let pipeline = ScreenPipeline {
            label: shape.label,
            shader: shape.shader,
            fragment: shape.fragment,
            bind_groups: &bind_groups,
            formats: shape.formats,
            blend: None,
        }
        .create(device);
        Self {
            pipeline,
            layout,
            reads_maps: shape.maps.is_some(),
        }
    }

    /// The bind group giving `settings` and `textures` to the pass's shader.
    fn bind(&self, device: &Device, settings: &Buffer, textures: &[&TextureView]) -> BindGroup {
        create_bind_group(device, &self.layout, settings, textures)
    }

    /// Draws the pass into `pass` with `group`, reading `reads`' view, G-buffer and, if it does, shadow maps.
    fn draw(&self, pass: &mut RenderPass<'_>, reads: &FrameReads<'_>, group: &BindGroup) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, reads.view.bind_group(), &[]);
        pass.set_bind_group(GBUFFER_GROUP, reads.gbuffer.bind_group(), &[]);
        pass.set_bind_group(SHADOW_GROUP, group, &[]);
        if self.reads_maps {
            pass.set_bind_group(MAPS_GROUP, reads.maps, &[]);
        }
        draw_screen_triangle(pass);
    }
}

/// The `hidden` pass: the sprites' pipelines, and how its shader declares its settings and the front and back.
struct HiddenStage {
    pipelines: SpritePipelines,
    layout: BindGroupLayout,
}

impl HiddenStage {
    /// The pass reading `view`, and the sprites' textures as `textures` and `pages` bind them.
    fn new(device: &Device, view: &ViewUniform, textures: &GpuTextures, pages: &GpuPages) -> Self {
        let layout = create_layout(device, "render.shadows.hidden", 1);
        let pipelines = SpritePipelines::new(
            device,
            view,
            textures,
            pages,
            &SpritePipelinesShape {
                shader: HIDDEN_SHADER,
                vertex: VERTEX_MAIN,
                plain: SpriteEntry {
                    label: "render.shadows.hidden.plain",
                    fragment: "fragment_hidden_plain",
                },
                packed: SpriteEntry {
                    label: "render.shadows.hidden.packed",
                    fragment: "fragment_hidden_packed",
                },
                groups: &[&layout],
                targets: &[Some(ColorTargetState::from(HIDDEN.format))],
                depth_stencil: Some(depth_stencil_state()),
            },
        );
        Self { pipelines, layout }
    }
}

/// The six passes of the shadows, in order, and how the passes after them read the shadows.
struct Stages {
    depth: Stage,
    hidden: HiddenStage,
    march: Stage,
    temporal: Stage,
    rows: Stage,
    columns: Stage,
    /// How the lighting and the output declare the [`ShadowPass::mask_group`].
    mask: BindGroupLayout,
}

impl Stages {
    /// The passes reading `view` and `gbuffer`, the sprites' textures as `textures` and `pages` bind them, and the
    /// shadow maps as `maps` declares them.
    fn new(
        device: &Device,
        view: &ViewUniform,
        gbuffer: &GBuffer,
        (textures, pages): (&GpuTextures, &GpuPages),
        maps: &BindGroupLayout,
    ) -> Self {
        let stage = |shape: StageShape<'_>| Stage::new(device, view, gbuffer, &shape);
        Self {
            depth: stage(StageShape {
                label: "render.shadows.depth",
                shader: DEPTH_SHADER,
                fragment: FRAGMENT_MAIN,
                textures: 0,
                formats: &[DEPTHS.format, GUIDE.format],
                maps: None,
            }),
            hidden: HiddenStage::new(device, view, textures, pages),
            march: stage(StageShape {
                label: "render.shadows.march",
                shader: MARCH_SHADER,
                fragment: FRAGMENT_MAIN,
                textures: 3,
                formats: &[FOUND.format],
                maps: Some(maps),
            }),
            temporal: stage(StageShape {
                label: "render.shadows.temporal",
                shader: TEMPORAL_SHADER,
                fragment: FRAGMENT_MAIN,
                textures: 5,
                formats: &[HISTORY.format],
                maps: None,
            }),
            rows: stage(StageShape {
                label: "render.shadows.rows",
                shader: BLUR_SHADER,
                fragment: "fragment_rows",
                textures: 3,
                formats: &[ROWS.format],
                maps: None,
            }),
            columns: stage(StageShape {
                label: "render.shadows.columns",
                shader: BLUR_SHADER,
                fragment: "fragment_columns",
                textures: 3,
                formats: &[FILTERED.format],
                maps: None,
            }),
            mask: create_layout(device, "render.shadows.mask", MASK_TEXTURES),
        }
    }
}

/// What [`ShadowPass::prepare`] needs of the frame.
pub(crate) struct ShadowFrame<'a> {
    /// What the shadows may cost; `None`: off.
    pub(crate) quality: Option<ShadowQuality>,
    pub(crate) look: Shadows,
    /// The screen's pixels.
    pub(crate) screen: UVec2,
    /// How much the depth buffer's value grows per meter along the view.
    pub(crate) depth_per_meter: f32,
    /// The lights casting shadows, each in its channel.
    pub(crate) casters: &'a ShadowCasters,
    /// The meshes casting shadows into the shadow maps.
    pub(crate) meshes: &'a MeshCasters,
}

/// What the shadows' passes read to record a frame.
struct FrameReads<'a> {
    stages: &'a Stages,
    view: &'a ViewUniform,
    gbuffer: &'a GBuffer,
    sprites: &'a FrameSprites<'a>,
    /// What the march reads of the shadow maps.
    maps: &'a BindGroup,
}

/// The shadows' passes, their settings, and their images while they are on.
pub(crate) struct ShadowPass {
    stages: Stages,
    maps: ShadowMaps,
    settings: Buffer,
    /// Counts the frames, for the noise.
    frame: u32,
    /// `None` while the shadows are off.
    targets: Option<Targets>,
    /// The [`mask_group`](Self::mask_group) while the shadows are off: the settings, which give no channel a light,
    /// and textures of a texel, never read.
    idle_mask_group: BindGroup,
}

impl ShadowPass {
    /// The passes, reading `view` and `gbuffer`, and the sprites' textures as `textures` and `pages` bind them; off
    /// until [`prepare`](Self::prepare) says otherwise.
    pub(crate) fn new(
        device: &Device,
        view: &ViewUniform,
        gbuffer: &GBuffer,
        textures: &GpuTextures,
        pages: &GpuPages,
    ) -> Self {
        let maps = ShadowMaps::new(device);
        let stages = Stages::new(device, view, gbuffer, (textures, pages), maps.layout());
        let settings = device.create_buffer(&BufferDescriptor {
            label: Some(SHADOWS_ZONE),
            size: SETTINGS_SIZE,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let texel = |target: RenderTarget| target.create(device, UVec2::ONE);
        let idle_mask_group = create_bind_group(
            device,
            &stages.mask,
            &settings,
            &[&texel(FILTERED), &texel(DEPTHS)],
        );
        Self {
            stages,
            maps,
            settings,
            frame: 0,
            targets: None,
            idle_mask_group,
        }
    }

    /// Prepares the shadows of `frame`: makes the images when the shadows turn on or the screen's size or the
    /// resolution changes, their history empty, frees them when they turn off, sets the settings, and prepares the
    /// shadow maps.
    pub(crate) fn prepare(&mut self, device: &Device, queue: &Queue, frame: &ShadowFrame<'_>) {
        let Some(quality) = frame.quality else {
            self.targets = None;
            self.maps.release(device);
            queue.write_buffer(&self.settings, 0, bytemuck::bytes_of(&idle_settings()));
            return;
        };
        let scale = quality.resolution.scale();
        if self
            .targets
            .as_ref()
            .is_none_or(|targets| targets.screen != frame.screen || targets.scale != scale)
        {
            self.targets = Some(Targets::new(
                device,
                &self.stages,
                &self.settings,
                frame.screen,
                scale,
            ));
        }
        let targets = self.targets.as_ref().expect("made above");
        self.frame = self.frame.wrapping_add(1);
        let mut settings = GpuShadowSettings {
            scale,
            steps: quality.steps.max(1),
            frame: self.frame,
            thickness_m: frame.look.thickness_m,
            has_history: u32::from(targets.has_history),
            depth_per_meter: frame.depth_per_meter,
            ..idle_settings()
        };
        for (channel, light) in frame.casters.channels().iter().enumerate() {
            let Some(light) = light else {
                continue;
            };
            let (position, kind, reach) = match light.light {
                ShadowLight::Sun { direction } => {
                    (direction, LightKind::Sun, frame.look.sun_reach_m)
                }
                ShadowLight::Point {
                    position, range_m, ..
                } => (position, LightKind::Point, range_m),
            };
            settings.lights[channel] = position.extend(kind.code_f32());
            settings.reaches[channel] = reach;
            settings.strengths[channel] = light.strength;
            settings.new_channels |= u32::from(light.is_new) << channel;
        }
        queue.write_buffer(&self.settings, 0, bytemuck::bytes_of(&settings));
        self.maps.prepare(
            device,
            queue,
            frame.meshes,
            frame.casters.channels(),
            &quality,
        );
    }

    /// How the passes reading the shadows declare the [`mask_group`](Self::mask_group)
    /// (`shaders/shadow_mask.wgsl`).
    pub(crate) fn mask_layout(&self) -> &BindGroupLayout {
        &self.stages.mask
    }

    /// The shadow maps, as the march reads them: for the volumetric fog, which looks for its lights in them too.
    pub(crate) fn maps_group(&self) -> &BindGroup {
        self.maps.group()
    }

    /// How a shader seen by `visibility` declares the settings at `binding` (`shadow` in
    /// `shaders/shadow_settings.wgsl`).
    pub(crate) fn settings_layout_entry(
        binding: u32,
        visibility: ShaderStages,
    ) -> BindGroupLayoutEntry {
        BindGroupLayoutEntry {
            binding,
            visibility,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: NonZeroU64::new(SETTINGS_SIZE),
            },
            count: None,
        }
    }

    /// The settings, bound at `binding`.
    pub(crate) fn settings_entry(&self, binding: u32) -> BindGroupEntry<'_> {
        BindGroupEntry {
            binding,
            resource: self.settings.as_entire_binding(),
        }
    }

    /// How the volumetric fog declares the shadow maps.
    pub(crate) fn maps_layout(&self) -> &BindGroupLayout {
        self.maps.layout()
    }

    /// The settings and the frame's smoothed shadows, for the passes reading them after the shadows' passes.
    pub(crate) fn mask_group(&self) -> &BindGroup {
        self.targets
            .as_ref()
            .map_or(&self.idle_mask_group, Targets::mask_group)
    }

    /// Records into `encoder` the shadow maps to draw again, then the shadows' passes, reading `view`, `gbuffer`
    /// and `sprites`, timed by `timer`; returns their draw calls: none while the shadows are off.
    pub(crate) fn record(
        &mut self,
        encoder: &mut CommandEncoder,
        timer: &mut GpuTimer,
        view: &ViewUniform,
        gbuffer: &GBuffer,
        sprites: &FrameSprites<'_>,
    ) -> u32 {
        let Some(targets) = self.targets.as_mut() else {
            return 0;
        };
        let map_draws = self.maps.record(encoder, timer);
        map_draws
            + targets.record(
                encoder,
                timer,
                &FrameReads {
                    stages: &self.stages,
                    view,
                    gbuffer,
                    sprites,
                    maps: self.maps.group(),
                },
            )
    }
}

/// The settings giving no channel a light.
fn idle_settings() -> GpuShadowSettings {
    let mut settings = GpuShadowSettings::default();
    for light in &mut settings.lights {
        *light = Vec4::ZERO.with_w(LightKind::NoLight.code_f32());
    }
    settings
}

/// How a shader declares the shadows' settings and `textures` textures, read texel by texel, in a group.
fn create_layout(device: &Device, label: &str, textures: u32) -> BindGroupLayout {
    let settings = ShadowPass::settings_layout_entry(SETTINGS_BINDING, ShaderStages::FRAGMENT);
    let textures = (SETTINGS_BINDING + 1..=textures).map(|binding| BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: false },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    });
    let entries: Vec<BindGroupLayoutEntry> = [settings].into_iter().chain(textures).collect();
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &entries,
    })
}

/// The bind group giving `settings` and `textures`, in order, to shaders declaring `layout` (a [`create_layout`]).
fn create_bind_group(
    device: &Device,
    layout: &BindGroupLayout,
    settings: &Buffer,
    textures: &[&TextureView],
) -> BindGroup {
    let settings = BindGroupEntry {
        binding: SETTINGS_BINDING,
        resource: settings.as_entire_binding(),
    };
    let textures = textures
        .iter()
        .zip(SETTINGS_BINDING + 1..)
        .map(|(view, binding)| BindGroupEntry {
            binding,
            resource: BindingResource::TextureView(view),
        });
    let entries: Vec<BindGroupEntry> = [settings].into_iter().chain(textures).collect();
    device.create_bind_group(&BindGroupDescriptor {
        label: Some(SHADOWS_ZONE),
        layout,
        entries: &entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_uniform::assert_shader_is_valid;

    #[test]
    fn shaders_compile() {
        for shader in [
            DEPTH_SHADER,
            HIDDEN_SHADER,
            MARCH_SHADER,
            TEMPORAL_SHADER,
            BLUR_SHADER,
        ] {
            assert_shader_is_valid(shader);
        }
    }

    #[test]
    fn settings_layout_matches_the_shader() {
        // Six `vec4<f32>`, then four `u32`, an `f32`, a `u32` and an `f32`, padded to 16 bytes.
        assert_eq!(SETTINGS_SIZE, 128);
        assert_eq!(SETTINGS_SIZE % 16, 0);
    }

    #[test]
    fn the_light_kinds_and_channels_are_the_shader_s() {
        let shader = include_str!("shaders/shadow_settings.wgsl");
        for (kind, name) in [
            (LightKind::NoLight, "NO_LIGHT"),
            (LightKind::Sun, "SUN"),
            (LightKind::Point, "POINT"),
        ] {
            assert!(shader.contains(&format!("const {name}: u32 = {}u;", kind as u32)));
        }
        assert!(shader.contains(&format!("const SHADOW_CHANNELS: u32 = {SHADOW_CHANNELS}u;")));
        assert!(shader.contains(&format!("array<vec4<f32>, {SHADOW_CHANNELS}>")));
    }

    #[test]
    fn a_channel_per_component_of_the_images() {
        for target in [FOUND, HISTORY] {
            assert_eq!(target.format.components() as usize, SHADOW_CHANNELS);
        }
    }

    #[test]
    fn the_mask_group_s_textures_are_the_shader_s() {
        let shader = include_str!("shaders/shadow_mask.wgsl");
        for binding in SETTINGS_BINDING..=MASK_TEXTURES {
            assert!(shader.contains(&format!("@group(SHADOW_MASK_GROUP) @binding({binding})")));
        }
        assert!(!shader.contains(&format!("@binding({})", MASK_TEXTURES + 1)));
    }
}
