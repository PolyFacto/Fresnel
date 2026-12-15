//! Lights the G-buffer (ADR 0043): each pixel under the frame's lights, those its tile lists (ADR 0044),
//! physically based, area lights through their tables (ADR 0079), kept off what the shadows say hides them
//! (ADR 0053) and by the ambient light of its place, reflecting what the screen-space reflections found (ADR 0084), veiled by the fog of the volumes there
//! (ADR 0080), the volumetric fog's cells or the height fog's closed form, into the light buffer, an HDR image
//! multiplied by the exposure.

use fresnel_core::math::UVec2;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Device, FilterMode, Queue, RenderPass,
    RenderPipeline, Sampler, SamplerBindingType, ShaderStages, TextureFormat, TextureView,
};

use crate::fog_noise::FogNoise;
use crate::gbuffer::{GBUFFER_GROUP, GBuffer};
use crate::gpu_ambient::GpuAmbientBuffer;
use crate::gpu_fog::GpuFogBuffer;
use crate::gpu_lights::{GpuLights, LightBuffer, lights_entries, lights_layout_entries};
use crate::gpu_textures::{create_sampler, texture_entry};
use crate::lookup_texture::LookupTexture;
use crate::render_target::RenderTarget;
use crate::screen_pass::{FRAGMENT_MAIN, ScreenPipeline, draw_screen_triangle};
use crate::view_uniform::{ViewUniform, with_view};
use crate::volumetric_fog_pass::VolumetricFogPass;

/// The lighting shader: a triangle covering the screen, reading the G-buffer, the tiles' lights and the shadows.
const SHADER: &str = with_view!(
    "shaders/octahedral.wgsl",
    "shaders/screen_triangle.wgsl",
    "shaders/gbuffer.wgsl",
    "shaders/light_records.wgsl",
    "shaders/light_tiles.wgsl",
    "shaders/light_reach.wgsl",
    "shaders/shadow_settings.wgsl",
    "shaders/shadow_edges.wgsl",
    "shaders/shadow_mask.wgsl",
    "shaders/volume_shape.wgsl",
    "shaders/fog_density.wgsl",
    "shaders/ambient_light.wgsl",
    "shaders/fog_grid.wgsl",
    "shaders/fog_light.wgsl",
    "shaders/lighting.wgsl",
    "shaders/area_light.wgsl"
);

/// The light buffer: the lit image, multiplied by the exposure so that its values stay near those shown, where
/// three 11- and 10-bit floats keep 2 to 3 % of each (ADR 0043).
pub(crate) const LIGHT_BUFFER: RenderTarget = RenderTarget {
    label: "render.light_buffer",
    format: TextureFormat::Rg11b10Ufloat,
};

/// Where the shaders reading the frame's lights bind them (`shaders/lighting.wgsl`,
/// `shaders/light_culling.wgsl`), after the view and the G-buffer.
pub(crate) const LIGHTS_GROUP: u32 = GBUFFER_GROUP + 1;
/// Where the lighting binds the shadows (`SHADOW_MASK_GROUP` in `shaders/lighting.wgsl`), after the lights.
const SHADOW_MASK_GROUP: u32 = LIGHTS_GROUP + 1;

/// The area lights' tables (`shaders/area_light.wgsl`), 64 × 64 texels of half floats fitted to the lighting's BRDF
/// by `fresnel_tools ltc-fit`, rows by roughness, columns by √(1 − cos θ) of the view: the inverse matrices of
/// linearly transformed cosines, four values each, then the reflections' magnitudes and Fresnel parts.
const AREA_LIGHT_TABLES: [LookupTexture; 2] = [
    LookupTexture {
        label: "render.area_light_matrices",
        width: AREA_LIGHT_TABLE_SIZE,
        height: AREA_LIGHT_TABLE_SIZE,
        format: TextureFormat::Rgba16Float,
        bytes: include_bytes!("ltc/matrix.bin"),
    },
    LookupTexture {
        label: "render.area_light_amplitudes",
        width: AREA_LIGHT_TABLE_SIZE,
        height: AREA_LIGHT_TABLE_SIZE,
        format: TextureFormat::Rg16Float,
        bytes: include_bytes!("ltc/amplitude.bin"),
    },
];

/// Texels along each side of the area lights' tables (`AREA_LIGHT_TABLE_SIZE` in `shaders/area_light.wgsl`).
const AREA_LIGHT_TABLE_SIZE: u32 = 64;

/// Where the lighting shader binds the area lights' tables, after the frame's lights, then the sampler reading them and
/// the volumetric fog's cells.
const AREA_LIGHT_TABLE_BINDINGS: [u32; 2] = [4, 5];
const LINEAR_SAMPLER_BINDING: u32 = 6;
/// Where the lighting shader binds the frame's fog (`fog` in `shaders/lighting.wgsl`), after the sampler, then the
/// volumetric fog's grid and cells from the next binding on, then the fog's noise and its sampler.
const FOG_BINDING: u32 = 7;
const FOG_GRID_BINDING: u32 = FOG_BINDING + 1;
const FOG_NOISE_BINDING: u32 = FOG_GRID_BINDING + 3;
/// Where the lighting shader binds the screen-space reflections (`reflections` in `shaders/lighting.wgsl`), after the
/// fog's noise and its sampler.
const REFLECTIONS_BINDING: u32 = FOG_NOISE_BINDING + 2;
/// Where the lighting shader binds the frame's ambient light (`ambient` in `shaders/lighting.wgsl`), after the
/// reflections.
const AMBIENT_BINDING: u32 = REFLECTIONS_BINDING + 1;

/// The area lights' tables on the GPU, and the sampler filtering between their cells.
struct AreaLightTables {
    views: [TextureView; 2],
    sampler: Sampler,
}

impl AreaLightTables {
    fn new(device: &Device, queue: &Queue) -> Self {
        Self {
            views: AREA_LIGHT_TABLES
                .each_ref()
                .map(|table| table.upload(device, queue)),
            sampler: create_sampler(device, FilterMode::Linear),
        }
    }
}

/// The lighting shader's entry point for frames with area lights; [`FRAGMENT_MAIN`] lights the others, the GPU
/// running more of its pixels at once without the area lights' code (`docs/performance.md`).
const FRAGMENT_WITH_AREA_LIGHTS: &str = "fragment_main_with_area_lights";

/// The lighting pipelines, the light buffer they draw into, and the bind group of the frame's lights.
pub(crate) struct LightingPass {
    /// For frames without area lights.
    pipeline: RenderPipeline,
    /// For frames with area lights.
    area_light_pipeline: RenderPipeline,
    layout: BindGroupLayout,
    /// The light buffer, the G-buffer's size.
    target: TextureView,
    area_light_tables: AreaLightTables,
    /// The lighting, the lights, the tiles' lists, the area lights' tables and the fog, bound as [`LIGHTS_GROUP`]:
    /// made again whenever the lights' buffers or the volumetric fog's are.
    bind_group: BindGroup,
}

impl LightingPass {
    /// The pass lighting `gbuffer` with `lights` through the camera of `view`, kept off what the shadows hide,
    /// read through `shadow_mask` (a [`ShadowPass::mask_layout`](crate::shadow_pass::ShadowPass::mask_layout)),
    /// veiled by `fog`, through `grid`'s cells while they are lit, into a light buffer of the G-buffer's size.
    pub(crate) fn new(
        device: &Device,
        queue: &Queue,
        (view, gbuffer): (&ViewUniform, &GBuffer),
        reads: &LightingReads<'_>,
        shadow_mask: &BindGroupLayout,
    ) -> Self {
        let layout = create_layout(device);
        let bind_groups = [view.layout(), gbuffer.layout(), &layout, shadow_mask];
        let [pipeline, area_light_pipeline] =
            [FRAGMENT_MAIN, FRAGMENT_WITH_AREA_LIGHTS].map(|fragment| {
                ScreenPipeline {
                    label: "render.lighting",
                    shader: SHADER,
                    fragment,
                    bind_groups: &bind_groups,
                    formats: &[LIGHT_BUFFER.format],
                    blend: None,
                }
                .create(device)
            });
        let area_light_tables = AreaLightTables::new(device, queue);
        Self {
            pipeline,
            area_light_pipeline,
            bind_group: create_bind_group(device, &layout, reads, &area_light_tables),
            layout,
            target: LIGHT_BUFFER.create(device, gbuffer.size()),
            area_light_tables,
        }
    }

    /// Makes the light buffer again at `size` physical pixels, the G-buffer's new size.
    pub(crate) fn resize(&mut self, device: &Device, size: UVec2) {
        self.target = LIGHT_BUFFER.create(device, size);
    }

    /// Reads `reads`, whose buffers were made again.
    pub(crate) fn bind(&mut self, device: &Device, reads: &LightingReads<'_>) {
        self.bind_group = create_bind_group(device, &self.layout, reads, &self.area_light_tables);
    }

    /// The light buffer, which the pass draws into.
    pub(crate) fn target(&self) -> &TextureView {
        &self.target
    }

    /// Lights `gbuffer` into `pass`, which draws into the light buffer, kept off what the shadows of
    /// `shadow_mask` (a [`ShadowPass::mask_group`](crate::shadow_pass::ShadowPass::mask_group)) hide, through the
    /// pipeline for frames with area lights if `has_area_lights`: one draw call.
    pub(crate) fn draw(
        &self,
        pass: &mut RenderPass<'_>,
        (view, gbuffer): (&ViewUniform, &GBuffer),
        shadow_mask: &BindGroup,
        has_area_lights: bool,
    ) {
        pass.set_pipeline(if has_area_lights {
            &self.area_light_pipeline
        } else {
            &self.pipeline
        });
        pass.set_bind_group(0, view.bind_group(), &[]);
        pass.set_bind_group(GBUFFER_GROUP, gbuffer.bind_group(), &[]);
        pass.set_bind_group(LIGHTS_GROUP, &self.bind_group, &[]);
        pass.set_bind_group(SHADOW_MASK_GROUP, shadow_mask, &[]);
        draw_screen_triangle(pass);
    }
}

/// The frame's lights the lighting shader reads, from binding 0 on (`shaders/lighting.wgsl`): the lights' records
/// and shapes, and the tiles' lists.
const LIGHT_BUFFERS: [LightBuffer; 4] = [
    LightBuffer::Lighting,
    LightBuffer::Lights,
    LightBuffer::Shapes,
    LightBuffer::Tiles { is_written: false },
];

/// What the lighting reads besides the G-buffer and the shadows: the frame's lights, its ambient light, its fog, the
/// volumetric fog's cells, the screen-space reflections.
pub(crate) struct LightingReads<'a> {
    pub(crate) lights: &'a GpuLights,
    pub(crate) ambient: &'a GpuAmbientBuffer,
    pub(crate) fog: &'a GpuFogBuffer,
    pub(crate) grid: &'a VolumetricFogPass,
    /// [`ReflectionPass::gathered`](crate::reflection_pass::ReflectionPass::gathered).
    pub(crate) reflections: &'a TextureView,
}

/// How the lighting shader declares the frame's lights, the area lights' tables, the fog, the volumetric fog and the
/// reflections.
fn create_layout(device: &Device) -> BindGroupLayout {
    let [lighting, lights, shapes, tiles] =
        lights_layout_entries(0, ShaderStages::FRAGMENT, LIGHT_BUFFERS);
    let [matrices, amplitudes] = AREA_LIGHT_TABLE_BINDINGS.map(texture_entry);
    let sampler = BindGroupLayoutEntry {
        binding: LINEAR_SAMPLER_BINDING,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Sampler(SamplerBindingType::Filtering),
        count: None,
    };
    let fog = GpuFogBuffer::layout_entry(FOG_BINDING, ShaderStages::FRAGMENT);
    let [grid, span, accumulated] = VolumetricFogPass::lighting_layout_entries(FOG_GRID_BINDING);
    let [noise, noise_sampler] =
        FogNoise::layout_entries(FOG_NOISE_BINDING, ShaderStages::FRAGMENT);
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("render.lighting"),
        entries: &[
            lighting,
            lights,
            shapes,
            tiles,
            matrices,
            amplitudes,
            sampler,
            fog,
            grid,
            span,
            accumulated,
            noise,
            noise_sampler,
            texture_entry(REFLECTIONS_BINDING),
            GpuAmbientBuffer::layout_entry(AMBIENT_BINDING, ShaderStages::FRAGMENT),
        ],
    })
}

/// The bind group giving `reads` and the area lights' `tables` to the lighting shader.
fn create_bind_group(
    device: &Device,
    layout: &BindGroupLayout,
    reads: &LightingReads<'_>,
    tables: &AreaLightTables,
) -> BindGroup {
    let [lighting, lights, shapes, tiles] = lights_entries(0, reads.lights, LIGHT_BUFFERS);
    let [matrices, amplitudes] = [0, 1].map(|index| BindGroupEntry {
        binding: AREA_LIGHT_TABLE_BINDINGS[index],
        resource: BindingResource::TextureView(&tables.views[index]),
    });
    let sampler = BindGroupEntry {
        binding: LINEAR_SAMPLER_BINDING,
        resource: BindingResource::Sampler(&tables.sampler),
    };
    let [grid, span, accumulated] = reads.grid.lighting_entries(FOG_GRID_BINDING);
    let [noise, noise_sampler] = reads.fog.noise().entries(FOG_NOISE_BINDING);
    device.create_bind_group(&BindGroupDescriptor {
        label: Some("render.lighting"),
        layout,
        entries: &[
            lighting,
            lights,
            shapes,
            tiles,
            matrices,
            amplitudes,
            sampler,
            reads.fog.entry(FOG_BINDING),
            grid,
            span,
            accumulated,
            noise,
            noise_sampler,
            BindGroupEntry {
                binding: REFLECTIONS_BINDING,
                resource: BindingResource::TextureView(reads.reflections),
            },
            reads.ambient.entry(AMBIENT_BINDING),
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
    fn both_entry_points_exist() {
        for fragment in [FRAGMENT_MAIN, FRAGMENT_WITH_AREA_LIGHTS] {
            assert!(SHADER.contains(&format!("fn {fragment}(")));
        }
    }

    #[test]
    fn the_shadows_are_bound_where_the_shader_reads_them() {
        assert!(include_str!("shaders/lighting.wgsl").contains(&format!(
            "const SHADOW_MASK_GROUP: u32 = {SHADOW_MASK_GROUP}u;"
        )));
    }

    #[test]
    fn the_area_light_tables_hold_every_texel_where_the_shader_reads_them() {
        for table in &AREA_LIGHT_TABLES {
            table.assert_holds_every_texel();
        }
        let shader = include_str!("shaders/area_light.wgsl");
        assert!(shader.contains(&format!(
            "const AREA_LIGHT_TABLE_SIZE: f32 = {AREA_LIGHT_TABLE_SIZE}.0;"
        )));
        for binding in AREA_LIGHT_TABLE_BINDINGS {
            assert!(shader.contains(&format!("@group(2) @binding({binding})")));
        }
    }

    #[test]
    fn the_fog_the_reflections_and_the_ambient_light_are_bound_where_the_shader_reads_them() {
        let shader = include_str!("shaders/lighting.wgsl");
        for (binding, declaration) in [
            (LINEAR_SAMPLER_BINDING, "var linear_sampler: sampler;"),
            (FOG_BINDING, "var<uniform> fog: Fog;"),
            (FOG_GRID_BINDING, "var<uniform> fog_grid: FogGrid;"),
            (
                FOG_GRID_BINDING + 1,
                "var<storage, read> fog_span: FogSpan;",
            ),
            (
                FOG_GRID_BINDING + 2,
                "var fog_accumulated: texture_3d<f32>;",
            ),
            (FOG_NOISE_BINDING, "var fog_noise: texture_3d<f32>;"),
            (FOG_NOISE_BINDING + 1, "var fog_noise_sampler: sampler;"),
            (REFLECTIONS_BINDING, "var reflections: texture_2d<f32>;"),
            (AMBIENT_BINDING, "var<uniform> ambient: Ambient;"),
        ] {
            assert!(
                shader.contains(&format!("@group(2) @binding({binding})\n{declaration}")),
                "{declaration}"
            );
        }
    }

    #[test]
    fn the_light_buffer_holds_four_bytes_a_pixel() {
        assert_eq!(LIGHT_BUFFER.format.block_copy_size(None), Some(4));
    }
}
