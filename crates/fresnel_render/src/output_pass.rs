//! Makes the frame's image: the light buffer blended with its bloom (ADR 0046), graded as the frame's
//! [`FramePostProcess`] says (ADR 0080), through the [`Tonemapping`] (ADR 0045); or, as the debug view shows, the
//! shadows of each light casting them, the lights per tile of the light culling, a layer of the G-buffer or the
//! screen-space reflections alone. With
//! the film grain and dithered, against bands in the 8-bit surface's gradients; or sRGB-encoded into the image the
//! edge anti-aliasing smooths, which adds the grain and dithers it.

use std::mem::size_of;
use std::num::NonZeroU64;

use bytemuck::{Pod, Zeroable};
use fresnel_core::math::Vec3;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Buffer, BufferBindingType,
    BufferDescriptor, BufferUsages, Device, Queue, RenderPass, RenderPipeline, SamplerBindingType,
    ShaderStages, TextureFormat, TextureSampleType, TextureView, TextureViewDimension,
};

use crate::anti_aliasing_pass::ENCODED_IMAGE;
use crate::bloom_pass::{BloomBlend, BloomPass};
use crate::camera::CameraView;
use crate::color::Color;
use crate::film_grain::FilmGrain;
use crate::gbuffer::{GBUFFER_GROUP, GBuffer};
use crate::gpu_lights::{GpuLights, LightBuffer, lights_entries, lights_layout_entries};
use crate::gpu_textures::texture_entry;
use crate::post_process::{FramePostProcess, GpuGrading};
use crate::screen_pass::{FRAGMENT_MAIN, ScreenPipeline, draw_screen_triangle};
use crate::tonemapping::Tonemapping;

/// The output shader: a triangle covering the screen, reading the light buffer and its bloom, the shadow mask, the
/// tiles' lights or the G-buffer.
const SHADER: &str = concat!(
    include_str!("shaders/octahedral.wgsl"),
    include_str!("shaders/screen_triangle.wgsl"),
    include_str!("shaders/gbuffer.wgsl"),
    include_str!("shaders/light_records.wgsl"),
    include_str!("shaders/light_tiles.wgsl"),
    include_str!("shaders/tonemapping.wgsl"),
    include_str!("shaders/filters.wgsl"),
    include_str!("shaders/dither.wgsl"),
    include_str!("shaders/grading.wgsl"),
    include_str!("shaders/film_grain.wgsl"),
    include_str!("shaders/thickness.wgsl"),
    include_str!("shaders/shadow_settings.wgsl"),
    include_str!("shaders/shadow_edges.wgsl"),
    include_str!("shaders/shadow_mask.wgsl"),
    include_str!("shaders/output.wgsl")
);

/// Where the light buffer, the settings, the frame's lights and the bloom are bound (`shaders/output.wgsl`), in
/// group 0: the [`LIGHT_BUFFERS`] from [`LIGHTS_BINDING`] on, then the bloom's finest level and its sampler, then
/// the screen-space reflections.
const LIGHT_BUFFER_BINDING: u32 = 0;
const SETTINGS_BINDING: u32 = 1;
const LIGHTS_BINDING: u32 = 2;
const BLOOM_BINDING: u32 = 4;
const BLOOM_SAMPLER_BINDING: u32 = 5;
const REFLECTIONS_BINDING: u32 = 6;
/// The frame's lights the output reads, for the heat map of the lights per tile: the lighting's settings and the
/// tiles' lists.
const LIGHT_BUFFERS: [LightBuffer; 2] = [
    LightBuffer::Lighting,
    LightBuffer::Tiles { is_written: false },
];
/// Where the output binds the shadows (`SHADOW_MASK_GROUP` in `shaders/output.wgsl`), after the G-buffer, then the
/// film grain (`FILM_GRAIN_GROUP`).
const SHADOW_MASK_GROUP: u32 = GBUFFER_GROUP + 1;
const FILM_GRAIN_GROUP: u32 = SHADOW_MASK_GROUP + 1;

/// The colors the lights' shadows show in, in the [`DebugView::Shadows`] view, slot after slot in turn
/// (`SLOT_COLORS` in `shaders/output.wgsl`), and the colors of the markers around the point, spot and area lights
/// casting them.
pub(crate) const SHADOW_SLOT_COLORS: [Color; 8] = [
    Color::new(1.0, 0.3, 0.3),
    Color::new(0.3, 1.0, 0.3),
    Color::new(0.3, 0.5, 1.0),
    Color::new(1.0, 0.9, 0.2),
    Color::new(1.0, 0.4, 1.0),
    Color::new(0.3, 1.0, 1.0),
    Color::new(1.0, 0.6, 0.2),
    Color::new(0.6, 0.4, 1.0),
];

/// What the frame's image shows: the picture, or, to check what the frame is made of, a debug view: the light
/// alone, the shadows, the lights per tile, a layer of the G-buffer, the bloom, the motion or the reflections.
///
/// With the `dev` feature, the renderer shows the one [`Renderer::set_debug_view`](crate::Renderer::set_debug_view)
/// chooses; otherwise always the picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DebugView {
    /// The lit picture.
    #[default]
    Picture,
    /// The light alone: the picture with white base colors and no emission.
    LightAlone,
    /// The shadows of each light casting them, each tinting the picture in grey in its slot's color, and in red
    /// stripes the places where more lights casting shadows meet than a place casts the shadows of (ADR 0083); the
    /// renderer circles the point, spot and area lights casting them in the same color.
    Shadows,
    /// The picture, with each volume's shape drawn in lines, and its blend margin fainter around it.
    Volumes,
    /// The picture, with each decal's box drawn in lines, the axis it projects along brighter, and the sprites
    /// refusing decals tinted magenta.
    Decals,
    /// The lights each tile of the light culling lists, as a heat map over the picture in grey.
    LightsPerTile,
    /// The base color, unlit.
    Albedo,
    /// The world-space normals, X, Y and Z as red, green and blue (0.5 for 0).
    Normal,
    /// The depth along the view: lighter is nearer, a contour line every meter.
    Depth,
    /// How far what each pixel shows reaches behind it, for the shadows: black for nothing, white for 2 m or more,
    /// magenta where it is unknown (plain sprites).
    Thickness,
    /// Roughness: black is polished, white is matte.
    Roughness,
    /// Metallic: white is metal.
    Metallic,
    /// Ambient occlusion: black is fully occluded.
    AmbientOcclusion,
    /// Emitted light, under the exposure, through the tonemapper.
    Emission,
    /// The bloom alone, through the tonemapper: what the picture blends in; black when it is off.
    Bloom,
    /// How far each pixel moved on the screen since the previous frame: red right, green down, grey for none,
    /// full color at 4 pixels.
    Motion,
    /// The screen-space reflections alone, through the tonemapper: what each surface reflects of the screen, grey
    /// where no ray found anything and the ambient light's reflection stands, or while they are off.
    Reflections,
}

impl DebugView {
    /// Every view, in the order the debug key cycles through them (`SHOW_*` in `shaders/output.wgsl`).
    pub const ALL: [Self; 17] = [
        Self::Picture,
        Self::LightAlone,
        Self::Shadows,
        Self::Volumes,
        Self::Decals,
        Self::LightsPerTile,
        Self::Albedo,
        Self::Normal,
        Self::Depth,
        Self::Thickness,
        Self::Roughness,
        Self::Metallic,
        Self::AmbientOcclusion,
        Self::Emission,
        Self::Bloom,
        Self::Motion,
        Self::Reflections,
    ];

    /// The view after this one, back to the first after the last.
    #[cfg(any(feature = "dev", test))]
    pub(crate) fn next(self) -> Self {
        Self::ALL[(self.code() as usize + 1) % Self::ALL.len()]
    }

    /// The view's name, for menus and messages: "Picture", "Light alone"...
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Picture => "Picture",
            Self::LightAlone => "Light alone",
            Self::Shadows => "Shadows",
            Self::Volumes => "Volumes",
            Self::Decals => "Decals",
            Self::LightsPerTile => "Lights per tile",
            Self::Albedo => "Albedo",
            Self::Normal => "Normal",
            Self::Depth => "Depth",
            Self::Thickness => "Thickness",
            Self::Roughness => "Roughness",
            Self::Metallic => "Metallic",
            Self::AmbientOcclusion => "Ambient occlusion",
            Self::Emission => "Emission",
            Self::Bloom => "Bloom",
            Self::Motion => "Motion",
            Self::Reflections => "Reflections",
        }
    }

    /// Whether the view shows the picture, as the player sees it or with something drawn over it: the picture,
    /// the light alone, the volumes and the decals, which grain as the picture does.
    pub(crate) fn shows_picture(self) -> bool {
        matches!(
            self,
            Self::Picture | Self::LightAlone | Self::Volumes | Self::Decals
        )
    }

    /// The view's number, as the shader reads it.
    fn code(self) -> u32 {
        Self::ALL
            .iter()
            .position(|view| *view == self)
            .expect("every view is listed") as u32
    }
}

/// Where the output draws the frame's image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OutputTarget {
    /// The surface, dithered: the frame shows it as it is.
    Surface,
    /// The image the edge anti-aliasing smooths into the surface, sRGB-encoded ([`ENCODED_IMAGE`]).
    EncodedImage,
}

/// The settings of the output shader (`Settings` in `shaders/output.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct OutputSettings {
    /// The depth buffer's value at the camera's target.
    target_depth: f32,
    /// How much the depth buffer's value grows per meter along the view.
    depth_per_meter: f32,
    /// An [`DebugView::code`].
    shown: u32,
    /// [`Exposure::scale`](crate::Exposure::scale): what the emission view multiplies emission by.
    exposure: f32,
    /// A [`Tonemapping::code`].
    tonemapping: u32,
    /// [`BloomBlend::intensity`]: the share of the light the bloom replaces, 0 when it is off.
    bloom_intensity: f32,
    /// [`BloomBlend::level_scale`]: what turns the bloom's finest level into the average of its levels.
    bloom_level_scale: f32,
    /// Where WGSL aligns the grading: on 16 bytes.
    padding: u32,
    /// The frame's grading.
    grading: GpuGrading,
}

/// Bytes of the settings in their buffer.
const SETTINGS_SIZE: u64 = size_of::<OutputSettings>() as u64;

/// The output pipelines, its settings, and the bind group reading the light buffer, the frame's lights and the
/// bloom.
pub(crate) struct OutputPass {
    /// Into the surface, of its format, dithered.
    surface_pipeline: RenderPipeline,
    /// Into the [`ENCODED_IMAGE`] the edge anti-aliasing reads.
    encoded_pipeline: RenderPipeline,
    layout: BindGroupLayout,
    settings: Buffer,
    /// The light buffer, the settings, the frame's lights, the bloom and the reflections: made again whenever the
    /// light buffer, the lights' buffers, the bloom's levels or the reflections' image are.
    bind_group: BindGroup,
    shown: DebugView,
}

impl OutputPass {
    /// The pass drawing into the surface, of `format`, or into the edge anti-aliasing's image, from `reads`,
    /// `gbuffer` and the shadows read through `shadow_mask` (a
    /// [`ShadowPass::mask_layout`](crate::shadow_pass::ShadowPass::mask_layout)), with the `film_grain`.
    pub(crate) fn new(
        device: &Device,
        format: TextureFormat,
        reads: &OutputReads<'_>,
        (gbuffer, shadow_mask): (&GBuffer, &BindGroupLayout),
        film_grain: &FilmGrain,
    ) -> Self {
        let layout = create_layout(device);
        let settings = device.create_buffer(&BufferDescriptor {
            label: Some("render.output"),
            size: SETTINGS_SIZE,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = create_bind_group(device, &layout, reads, &settings);
        let create_pipeline = |fragment, format| {
            ScreenPipeline {
                label: "render.output",
                shader: SHADER,
                fragment,
                bind_groups: &[&layout, gbuffer.layout(), shadow_mask, film_grain.layout()],
                formats: &[format],
                blend: None,
            }
            .create(device)
        };
        Self {
            surface_pipeline: create_pipeline(FRAGMENT_MAIN, format),
            encoded_pipeline: create_pipeline("fragment_encoded", ENCODED_IMAGE.format),
            layout,
            settings,
            bind_group,
            shown: DebugView::default(),
        }
    }

    /// Reads `reads`, one of them made again.
    pub(crate) fn bind(&mut self, device: &Device, reads: &OutputReads<'_>) {
        self.bind_group = create_bind_group(device, &self.layout, reads, &self.settings);
    }

    /// The view the frame's image shows.
    pub(crate) fn shown(&self) -> DebugView {
        self.shown
    }

    /// Shows `view` from the next frame on.
    #[cfg(feature = "dev")]
    pub(crate) fn show(&mut self, view: DebugView) {
        self.shown = view;
    }

    /// Sets the frame's settings: the depth seen through `camera`, looking at `target`, the exposure and grading
    /// of `post_process`, the `tonemapping` and how the `bloom` blends.
    pub(crate) fn prepare(
        &self,
        queue: &Queue,
        (camera, target): (&CameraView, Vec3),
        post_process: &FramePostProcess,
        tonemapping: Tonemapping,
        bloom: BloomBlend,
    ) {
        let settings = OutputSettings {
            target_depth: camera.clip_depth(target),
            depth_per_meter: camera.clip_depth_per_meter(),
            shown: self.shown.code(),
            exposure: post_process.exposure().scale(),
            tonemapping: tonemapping.code(),
            bloom_intensity: bloom.intensity,
            bloom_level_scale: bloom.level_scale,
            padding: 0,
            grading: GpuGrading::new(post_process),
        };
        queue.write_buffer(&self.settings, 0, bytemuck::bytes_of(&settings));
    }

    /// Draws the frame's image into `pass`, which draws into `target`, from the light buffer, `gbuffer` or the
    /// shadows of `shadow_mask` (a [`ShadowPass::mask_group`](crate::shadow_pass::ShadowPass::mask_group)), with
    /// the `film_grain`: one draw call.
    pub(crate) fn draw(
        &self,
        pass: &mut RenderPass<'_>,
        (gbuffer, shadow_mask): (&GBuffer, &BindGroup),
        film_grain: &FilmGrain,
        target: OutputTarget,
    ) {
        pass.set_pipeline(match target {
            OutputTarget::Surface => &self.surface_pipeline,
            OutputTarget::EncodedImage => &self.encoded_pipeline,
        });
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_bind_group(GBUFFER_GROUP, gbuffer.bind_group(), &[]);
        pass.set_bind_group(SHADOW_MASK_GROUP, shadow_mask, &[]);
        pass.set_bind_group(FILM_GRAIN_GROUP, film_grain.bind_group(), &[]);
        draw_screen_triangle(pass);
    }
}

/// What the output reads besides the G-buffer: the light buffer, the frame's lights, the bloom and the screen-space
/// reflections.
pub(crate) struct OutputReads<'a> {
    pub(crate) light_buffer: &'a TextureView,
    pub(crate) lights: &'a GpuLights,
    pub(crate) bloom: &'a BloomPass,
    /// [`ReflectionPass::gathered`](crate::reflection_pass::ReflectionPass::gathered).
    pub(crate) reflections: &'a TextureView,
}

/// How the output shader declares the light buffer, its settings, the frame's lights and the bloom.
fn create_layout(device: &Device) -> BindGroupLayout {
    let [lighting, tiles] =
        lights_layout_entries(LIGHTS_BINDING, ShaderStages::FRAGMENT, LIGHT_BUFFERS);
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("render.output"),
        entries: &[
            BindGroupLayoutEntry {
                binding: LIGHT_BUFFER_BINDING,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: false },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: SETTINGS_BINDING,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(SETTINGS_SIZE),
                },
                count: None,
            },
            lighting,
            tiles,
            BindGroupLayoutEntry {
                binding: BLOOM_BINDING,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: true },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: BLOOM_SAMPLER_BINDING,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Sampler(SamplerBindingType::Filtering),
                count: None,
            },
            texture_entry(REFLECTIONS_BINDING),
        ],
    })
}

/// The bind group giving `reads` and `settings` to the output shader.
fn create_bind_group(
    device: &Device,
    layout: &BindGroupLayout,
    reads: &OutputReads<'_>,
    settings: &Buffer,
) -> BindGroup {
    let [lighting, tiles] = lights_entries(LIGHTS_BINDING, reads.lights, LIGHT_BUFFERS);
    device.create_bind_group(&BindGroupDescriptor {
        label: Some("render.output"),
        layout,
        entries: &[
            BindGroupEntry {
                binding: LIGHT_BUFFER_BINDING,
                resource: BindingResource::TextureView(reads.light_buffer),
            },
            BindGroupEntry {
                binding: SETTINGS_BINDING,
                resource: settings.as_entire_binding(),
            },
            lighting,
            tiles,
            BindGroupEntry {
                binding: BLOOM_BINDING,
                resource: BindingResource::TextureView(reads.bloom.finest()),
            },
            BindGroupEntry {
                binding: BLOOM_SAMPLER_BINDING,
                resource: BindingResource::Sampler(reads.bloom.sampler()),
            },
            BindGroupEntry {
                binding: REFLECTIONS_BINDING,
                resource: BindingResource::TextureView(reads.reflections),
            },
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_uniform::assert_shader_is_valid;

    #[test]
    fn shader_compiles() {
        assert_shader_is_valid(SHADER);
    }

    #[test]
    fn settings_layout_matches_the_shader() {
        // Two `f32`, a `u32`, an `f32`, a `u32` and two `f32`, packed, then the grading on 16 bytes: a `mat3x3`
        // and three `vec3` each followed by a scalar.
        assert_eq!(SETTINGS_SIZE, 32 + 48 + 3 * 16);
    }

    #[test]
    fn the_views_are_numbered_as_the_shader_reads_them() {
        let shader = include_str!("shaders/output.wgsl");
        assert_eq!(DebugView::Shadows.code(), 2);
        assert!(shader.contains("const SHOW_SHADOWS: u32 = 2u;"));
        assert_eq!(DebugView::Volumes.code(), 3);
        assert!(shader.contains("const SHOW_VOLUMES: u32 = 3u;"));
        assert_eq!(DebugView::Decals.code(), 4);
        assert!(shader.contains("const SHOW_DECALS: u32 = 4u;"));
        assert_eq!(DebugView::Thickness.code(), 9);
        assert!(shader.contains("const SHOW_THICKNESS: u32 = 9u;"));
        assert_eq!(DebugView::Emission.code(), 13);
        assert_eq!(DebugView::Bloom.code(), 14);
        assert!(shader.contains("const SHOW_AMBIENT_OCCLUSION: u32 = 12u;"));
        assert!(shader.contains("const SHOW_BLOOM: u32 = 14u;"));
        assert_eq!(DebugView::Motion.code(), 15);
        assert!(shader.contains("const SHOW_MOTION: u32 = 15u;"));
        assert_eq!(DebugView::Reflections.code(), 16);
        assert!(shader.contains("const SHOW_REFLECTIONS: u32 = 16u;"));
        assert!(shader.contains(&format!(
            "@group(0) @binding({REFLECTIONS_BINDING})\nvar reflections: texture_2d<f32>;"
        )));
    }

    #[test]
    fn the_shadows_and_the_grain_are_bound_where_the_shader_reads_them() {
        let shader = include_str!("shaders/output.wgsl");
        assert!(shader.contains(&format!(
            "const SHADOW_MASK_GROUP: u32 = {SHADOW_MASK_GROUP}u;"
        )));
        assert!(shader.contains(&format!(
            "const FILM_GRAIN_GROUP: u32 = {FILM_GRAIN_GROUP}u;"
        )));
    }

    #[test]
    fn the_shadow_view_colors_match_the_markers() {
        let shader = include_str!("shaders/output.wgsl");
        assert!(shader.contains(&format!("array<vec3<f32>, {}>", SHADOW_SLOT_COLORS.len())));
        for color in SHADOW_SLOT_COLORS {
            let declared = format!(
                "vec3<f32>({:?}, {:?}, {:?})",
                color.red, color.green, color.blue
            );
            assert!(shader.contains(&declared), "{declared}");
        }
    }

    #[test]
    fn every_view_has_a_name_of_its_own() {
        let mut names: Vec<&str> = DebugView::ALL.iter().map(|view| view.name()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), DebugView::ALL.len());
    }

    #[test]
    fn the_views_cycle_through_every_layer_from_the_picture() {
        let mut view = DebugView::default();
        let mut seen = vec![view];
        for _ in 1..DebugView::ALL.len() {
            view = view.next();
            seen.push(view);
        }
        assert_eq!(seen, DebugView::ALL);
        assert_eq!(view.next(), DebugView::Picture, "back to the picture");
    }
}
