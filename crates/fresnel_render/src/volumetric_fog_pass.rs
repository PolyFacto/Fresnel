//! The volumetric fog (ADR 0080): the light the mist of the [`Fog`](crate::Fog) volumes scatters towards the camera,
//! found in a grid of cells over the view (`shaders/fog_grid.wgsl`), at the [`VolumetricFogQuality`] the player chose.
//!
//! Each frame, after the light culling (which finds the depths the frame shows, the grid's span, and lists the
//! lights reaching each column of cells) and the shadow maps, one compute pass, a workgroup per column, twice: the
//! first lights each cell (`shaders/volumetric_fog.wgsl`), the second blends it with the previous frame's cells found
//! where they stood, within what the first found around it, then accumulates the slices towards the camera
//! (`shaders/volumetric_fog_blend.wgsl`). The lighting reads the result, in place of the height fog's closed form
//! (`shaders/lighting.wgsl`). The blended cells alternate between two textures: one frame writes the one the previous
//! frame read.
//!
//! The grid is anchored to the world (`shaders/fog_grid.wgsl`): [`VolumetricFogPass::prepare`] finds where the screen
//! stands over cells that keep their place as the camera pans.

use std::mem::size_of;
use std::time::Duration;

use bytemuck::{Pod, Zeroable};
use fresnel_core::log::Level;
use fresnel_core::math::{DVec3, UVec2, UVec3, Vec2, Vec3};
use fresnel_core::{debug, log_every};
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Buffer, BufferAddress, BufferBindingType,
    BufferDescriptor, BufferUsages, CommandEncoder, ComputePassDescriptor, ComputePipeline,
    ComputePipelineDescriptor, Device, Extent3d, FilterMode, PipelineCompilationOptions, Queue,
    Sampler, ShaderStages, StorageTextureAccess, TextureDescriptor, TextureDimension,
    TextureFormat, TextureSampleType, TextureUsages, TextureView, TextureViewDescriptor,
    TextureViewDimension,
};

use crate::camera::CameraView;
use crate::fog_noise::FogNoise;
use crate::gbuffer::{GBUFFER_GROUP, GBuffer};
use crate::gpu_ambient::GpuAmbientBuffer;
use crate::gpu_fog::GpuFogBuffer;
use crate::gpu_lights::{
    GpuLights, LightBuffer, buffer_binding, buffer_entry, lights_entries, lights_layout_entries,
};
use crate::gpu_textures::create_sampler;
use crate::gpu_timer::GpuTimer;
use crate::lighting_pass::LIGHTS_GROUP;
use crate::pipeline::shader_and_layout;
use crate::shadow_pass::ShadowPass;
use crate::view_uniform::{ViewUniform, with_view};
use crate::volumetric_fog::VolumetricFogQuality;

/// The compute pass lighting the cells. Also its name in the GPU timings.
const FOG_PASS: &str = "render.volumetric_fog";
/// The shader lighting the cells: a workgroup per column of cells, reading the frame's lights, its fog and the shadow
/// maps.
const SHADER: &str = with_view!(
    "shaders/octahedral.wgsl",
    "shaders/gbuffer.wgsl",
    "shaders/light_records.wgsl",
    "shaders/light_tiles.wgsl",
    "shaders/light_reach.wgsl",
    "shaders/volume_shape.wgsl",
    "shaders/fog_density.wgsl",
    "shaders/ambient_light.wgsl",
    "shaders/fog_grid.wgsl",
    "shaders/fog_light.wgsl",
    "shaders/shadow_settings.wgsl",
    "shaders/shadow_meshes.wgsl",
    "shaders/volumetric_fog.wgsl"
);
/// The shader blending the cells with the previous frame's and accumulating them: a workgroup per column of cells.
const BLEND_SHADER: &str = with_view!("shaders/fog_grid.wgsl", "shaders/volumetric_fog_blend.wgsl");
/// The shaders' entry points.
const LIGHT_ENTRY: &str = "light_cells";
const BLEND_ENTRY: &str = "blend_cells";
/// Where the shader lighting the cells binds the shadow maps (`shaders/shadow_meshes.wgsl`), after its own group.
const MAPS_GROUP: u32 = LIGHTS_GROUP + 1;
/// Where the shader blending the cells binds its group, after the view.
const BLEND_GROUP: u32 = 1;
/// The cells' format: half floats, as the light buffer's values (exposed) and a meter's extinction need.
const CELL_FORMAT: TextureFormat = TextureFormat::Rgba16Float;
/// Interval between two warnings about a grid too large for the GPU, which may repeat every frame.
const REPORT_INTERVAL: Duration = Duration::from_secs(5);
/// What the frame's jitter grows by each frame across a cell, down it and along the view, modulo 1: the first three
/// powers of the inverse of the root of x⁴ = x + 1, the golden ratio's kin in three dimensions, which spread the
/// sample points of any run of frames evenly through their cells (Roberts' sequence).
const JITTER_STEP: DVec3 = DVec3::new(
    0.819_172_513_396_164_5,
    0.671_043_606_703_789_3,
    0.549_700_477_901_970_3,
);
/// Where the jitter starts: the cells' middles.
const FIRST_JITTER: f64 = 0.5;
/// The screen's top-left corner in clip space, at the nearest depth.
const TOP_LEFT_CLIP: Vec3 = Vec3::new(-1.0, 1.0, 0.0);
/// Columns, rows and slices the grid holds beyond those the screen spans: a column and a row, so that cells anchored
/// to the world cover the screen wherever it stands over them.
const ANCHORING_CELLS: UVec3 = UVec3::new(1, 1, 0);

/// The bindings of the shader lighting the cells in its group (`shaders/volumetric_fog.wgsl`): the frame's lighting,
/// lights and shapes from 0, then these.
const LISTS_BINDING: u32 = 3;
const FOG_BINDING: u32 = 4;
const SHADOW_BINDING: u32 = 5;
const GRID_BINDING: u32 = 6;
const SPAN_BINDING: u32 = 7;
const LIT_CELLS_BINDING: u32 = 8;
const FOG_NOISE_BINDING: u32 = 9;
const AMBIENT_BINDING: u32 = FOG_NOISE_BINDING + 2;

/// The bindings of the shader blending the cells in its group (`shaders/volumetric_fog_blend.wgsl`).
const BLEND_GRID_BINDING: u32 = 0;
const BLEND_SPAN_BINDING: u32 = 1;
const BLEND_PREVIOUS_SPAN_BINDING: u32 = 2;
const BLEND_LIT_CELLS_BINDING: u32 = 3;
const BLEND_PREVIOUS_CELLS_BINDING: u32 = 4;
const BLEND_SAMPLER_BINDING: u32 = 5;
const BLEND_CELLS_BINDING: u32 = 6;
const BLEND_ACCUMULATED_BINDING: u32 = 7;

/// The frame's lights the fog's shader reads, from binding 0 on; the columns' lists follow, laid out as the tiles'.
const LIGHT_BUFFERS: [LightBuffer; 3] = [
    LightBuffer::Lighting,
    LightBuffer::Lights,
    LightBuffer::Shapes,
];

/// The grid as the shaders read it (`FogGrid` in `shaders/fog_grid.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
struct GpuFogGrid {
    /// Columns, rows and slices: a column and a row more than the screen spans.
    cells: UVec3,
    /// What turns the previous frame's exposed light into this frame's.
    history_scale: f32,
    /// The share of a cell the frame's sample points are moved across it, down it and along the view.
    jitter: Vec3,
    /// 1 when the previous frame's cells hold the fog.
    has_history: u32,
    /// Meters a cell spans across the screen and up it.
    cell_size_m: Vec2,
    /// Where the screen's top-left corner stands in the grid, in cells: within its first cell.
    origin: Vec2,
    /// [`origin`](Self::origin) at the previous frame.
    previous_origin: Vec2,
    /// 1 when the grid is lit this frame.
    is_enabled: u32,
    /// Rounds the size up to a multiple of 16 bytes, as uniform buffers need.
    padding: u32,
}

/// Bytes of the grid in its buffer.
const GRID_SIZE: BufferAddress = size_of::<GpuFogGrid>() as BufferAddress;
/// Bytes of the depths the frame shows (`ShownDepthsFound` in `shaders/light_culling.wgsl`): two `u32`.
const SHOWN_DEPTHS_SIZE: BufferAddress = 2 * size_of::<u32>() as BufferAddress;
/// Bytes of the depths the grid spans (`FogSpan` in `shaders/fog_grid.wgsl`): two `f32`.
const SPAN_SIZE: BufferAddress = 2 * size_of::<f32>() as BufferAddress;
/// Bytes of a value of the columns' lists (a count or a light's index).
const LIST_VALUE_SIZE: BufferAddress = size_of::<u32>() as BufferAddress;

/// The cells on the GPU: as each frame lights them; blended with the previous frames', two textures, one written by
/// each frame, which the next reads; and what reaches the camera down to each slice.
struct GridTextures {
    /// Columns, rows and slices.
    size: UVec3,
    lit: TextureView,
    cells: [TextureView; 2],
    accumulated: TextureView,
}

impl GridTextures {
    /// The textures of a grid of `size` cells.
    fn new(device: &Device, size: UVec3) -> Self {
        let create = |label| {
            device
                .create_texture(&TextureDescriptor {
                    label: Some(label),
                    size: Extent3d {
                        width: size.x,
                        height: size.y,
                        depth_or_array_layers: size.z,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D3,
                    format: CELL_FORMAT,
                    usage: TextureUsages::STORAGE_BINDING | TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .create_view(&TextureViewDescriptor::default())
        };
        debug!(
            "volumetric fog's cells made: {}×{}×{}",
            size.x, size.y, size.z
        );
        Self {
            size,
            lit: create("render.volumetric_fog.lit_cells"),
            cells: [
                create("render.volumetric_fog.cells"),
                create("render.volumetric_fog.cells"),
            ],
            accumulated: create("render.volumetric_fog.accumulated"),
        }
    }
}

/// What [`VolumetricFogPass::prepare`] needs of the frame.
pub(crate) struct FogGridFrame<'a> {
    /// What the fog may cost; `None`: off.
    pub(crate) quality: Option<VolumetricFogQuality>,
    pub(crate) camera: &'a CameraView,
    /// [`Exposure::scale`](crate::Exposure::scale) of the frame.
    pub(crate) exposure: f32,
    /// Lights a tile of the screen lists, at most: a column of cells lists as many.
    pub(crate) max_lights_per_tile: u32,
    /// Whether a volume carrying fog is in view.
    pub(crate) has_fog: bool,
}

/// What the shader lighting the cells reads besides the pass's own: the frame's lights, its fog, the shadows'
/// settings.
pub(crate) struct FogInputs<'a> {
    pub(crate) lights: &'a GpuLights,
    pub(crate) fog: &'a GpuFogBuffer,
    pub(crate) ambient: &'a GpuAmbientBuffer,
    pub(crate) shadows: &'a ShadowPass,
}

/// What the fog's shaders bind of the pass's own: its buffers, its cells, its sampler.
struct FogResources {
    /// How the shader lighting the cells declares its group, and the shader blending them its own.
    layout: BindGroupLayout,
    blend_layout: BindGroupLayout,
    sampler: Sampler,
    /// The grid's settings (`GpuFogGrid`).
    grid: Buffer,
    /// The depths this frame shows, which the light culling finds.
    shown_depths: Buffer,
    /// The depths the grid spans this frame, which the light culling finds from those, and the previous frame's,
    /// copied after the cells are lit.
    span: Buffer,
    previous_span: Buffer,
    /// The columns' lists of lights, which the light culling fills.
    lists: Buffer,
    /// Bytes of [`lists`](Self::lists).
    list_bytes: BufferAddress,
    textures: GridTextures,
}

impl FogResources {
    /// The group lighting the cells, with `inputs`.
    fn light_group(&self, device: &Device, inputs: &FogInputs<'_>) -> BindGroup {
        let [lighting, lights, shapes] = lights_entries(0, inputs.lights, LIGHT_BUFFERS);
        let [noise, noise_sampler] = inputs.fog.noise().entries(FOG_NOISE_BINDING);
        device.create_bind_group(&BindGroupDescriptor {
            label: Some(FOG_PASS),
            layout: &self.layout,
            entries: &[
                lighting,
                lights,
                shapes,
                buffer_binding(LISTS_BINDING, &self.lists),
                inputs.fog.entry(FOG_BINDING),
                inputs.shadows.settings_entry(SHADOW_BINDING),
                buffer_binding(GRID_BINDING, &self.grid),
                buffer_binding(SPAN_BINDING, &self.span),
                view_binding(LIT_CELLS_BINDING, &self.textures.lit),
                noise,
                noise_sampler,
                inputs.ambient.entry(AMBIENT_BINDING),
            ],
        })
    }

    /// The group blending the lit cells into the texture `written`, reading the other.
    fn blend_group(&self, device: &Device, written: usize) -> BindGroup {
        let textures = &self.textures;
        device.create_bind_group(&BindGroupDescriptor {
            label: Some(FOG_PASS),
            layout: &self.blend_layout,
            entries: &[
                buffer_binding(BLEND_GRID_BINDING, &self.grid),
                buffer_binding(BLEND_SPAN_BINDING, &self.span),
                buffer_binding(BLEND_PREVIOUS_SPAN_BINDING, &self.previous_span),
                view_binding(BLEND_LIT_CELLS_BINDING, &textures.lit),
                view_binding(BLEND_PREVIOUS_CELLS_BINDING, &textures.cells[1 - written]),
                BindGroupEntry {
                    binding: BLEND_SAMPLER_BINDING,
                    resource: BindingResource::Sampler(&self.sampler),
                },
                view_binding(BLEND_CELLS_BINDING, &textures.cells[written]),
                view_binding(BLEND_ACCUMULATED_BINDING, &textures.accumulated),
            ],
        })
    }

    /// The group lighting the cells with `inputs`, and those blending them, one writing each texture of cells.
    fn groups(&self, device: &Device, inputs: &FogInputs<'_>) -> FogGroups {
        FogGroups {
            light: self.light_group(device, inputs),
            blend: [0, 1].map(|written| self.blend_group(device, written)),
        }
    }
}

/// The groups of the fog's shaders.
struct FogGroups {
    /// Lights the cells.
    light: BindGroup,
    /// For each of the two textures of blended cells, the group writing it and reading the other.
    blend: [BindGroup; 2],
}

/// The volumetric fog's pipelines, its grid and cells, and what the light culling fills for it.
pub(crate) struct VolumetricFogPass {
    /// Lights the cells, then blends and accumulates them.
    light_pipeline: ComputePipeline,
    blend_pipeline: ComputePipeline,
    resources: FogResources,
    groups: FogGroups,
    /// The texture of blended cells this frame writes.
    written: usize,
    /// Frames lit, for the jitter.
    frame: u32,
    /// Whether the cells are lit this frame.
    is_enabled: bool,
    /// The previous frame's exposure, which its cells' light was multiplied by.
    previous_exposure: f32,
    /// Where the screen's top-left corner stood in the previous frame's grid, in cells.
    previous_origin: Vec2,
}

impl VolumetricFogPass {
    /// The pass reading `view`, the frame's `inputs` and, as `maps` declares them, the shadow maps; off until
    /// [`prepare`](Self::prepare) says otherwise.
    pub(crate) fn new(
        device: &Device,
        (view, gbuffer): (&ViewUniform, &GBuffer),
        maps: &BindGroupLayout,
        inputs: &FogInputs<'_>,
    ) -> Self {
        let layout = create_layout(device);
        let blend_layout = create_blend_layout(device);
        let buffer = |label, size, usage| {
            device.create_buffer(&BufferDescriptor {
                label: Some(label),
                size,
                usage: usage | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let grid = buffer(
            "render.volumetric_fog.grid",
            GRID_SIZE,
            BufferUsages::UNIFORM,
        );
        let shown_depths = buffer(
            "render.volumetric_fog.shown_depths",
            SHOWN_DEPTHS_SIZE,
            BufferUsages::STORAGE,
        );
        let span_usages = BufferUsages::STORAGE | BufferUsages::COPY_SRC;
        let span = buffer("render.volumetric_fog.span", SPAN_SIZE, span_usages);
        let previous_span = buffer(
            "render.volumetric_fog.previous_span",
            SPAN_SIZE,
            span_usages,
        );
        let list_bytes = LIST_VALUE_SIZE;
        let lists = buffer(
            "render.volumetric_fog.lists",
            list_bytes,
            BufferUsages::STORAGE,
        );
        let resources = FogResources {
            sampler: create_sampler(device, FilterMode::Linear),
            textures: GridTextures::new(device, UVec3::ONE),
            layout,
            blend_layout,
            grid,
            shown_depths,
            span,
            previous_span,
            lists,
            list_bytes,
        };
        Self {
            light_pipeline: create_pipeline(
                device,
                (SHADER, LIGHT_ENTRY),
                &[view.layout(), gbuffer.layout(), &resources.layout, maps],
            ),
            blend_pipeline: create_pipeline(
                device,
                (BLEND_SHADER, BLEND_ENTRY),
                &[view.layout(), &resources.blend_layout],
            ),
            groups: resources.groups(device, inputs),
            resources,
            written: 0,
            frame: 0,
            is_enabled: false,
            previous_exposure: 1.0,
            previous_origin: Vec2::ZERO,
        }
    }

    /// Reads `inputs`, whose buffers were made again, or its own cells and lists, made again by
    /// [`prepare`](Self::prepare).
    pub(crate) fn bind(&mut self, device: &Device, inputs: &FogInputs<'_>) {
        self.groups = self.resources.groups(device, inputs);
    }

    /// Sets the grid of `frame`: makes the cells again when their count changes and the columns' lists when their
    /// length does, finds where the screen stands over the cells, and moves the sample points within them. Returns
    /// whether it made something again, in which case the passes reading it must bind it again.
    pub(crate) fn prepare(
        &mut self,
        device: &Device,
        queue: &Queue,
        frame: &FogGridFrame<'_>,
    ) -> bool {
        // Made the first frame a fog volume is in view, then kept: a game without fog pays nothing.
        let is_made = self.resources.textures.size != UVec3::ONE;
        let cells = frame
            .quality
            .map(|quality| quality.cells() + ANCHORING_CELLS)
            .filter(|_| frame.has_fog || is_made)
            .filter(|cells| Self::fits(device, *cells, frame.max_lights_per_tile));
        let size = cells.unwrap_or(UVec3::ONE);
        let resources = &mut self.resources;
        let mut has_history = self.is_enabled;
        let mut is_remade = false;
        if size != resources.textures.size {
            resources.textures = GridTextures::new(device, size);
            has_history = false;
            is_remade = true;
        }
        let list_bytes = lists_bytes(size, frame.max_lights_per_tile);
        if list_bytes != resources.list_bytes {
            resources.list_bytes = list_bytes;
            resources.lists = device.create_buffer(&BufferDescriptor {
                label: Some("render.volumetric_fog.lists"),
                size: list_bytes,
                usage: BufferUsages::STORAGE,
                mapped_at_creation: false,
            });
            is_remade = true;
        }
        self.is_enabled = cells.is_some() && frame.has_fog;
        if self.is_enabled {
            self.written = 1 - self.written;
            self.frame = self.frame.wrapping_add(1);
        }
        let screen_cells = (size - ANCHORING_CELLS).max(UVec3::ONE).truncate();
        let cell_size_m = frame.camera.visible_size_m() / screen_cells.as_vec2();
        let origin = grid_origin(frame.camera, cell_size_m);
        let grid = GpuFogGrid {
            cells: size,
            history_scale: frame.exposure / self.previous_exposure,
            jitter: jitter(self.frame),
            has_history: u32::from(has_history && self.is_enabled),
            cell_size_m,
            origin,
            previous_origin: self.previous_origin,
            is_enabled: u32::from(self.is_enabled),
            padding: 0,
        };
        queue.write_buffer(&self.resources.grid, 0, bytemuck::bytes_of(&grid));
        self.previous_exposure = frame.exposure;
        self.previous_origin = origin;
        is_remade
    }

    /// Whether the lists of `cells`' columns, each as long as a tile's of `max_lights_per_tile`, fit in a buffer the
    /// GPU binds; warns when they do not, the fog then found in closed form.
    fn fits(device: &Device, cells: UVec3, max_lights_per_tile: u32) -> bool {
        let bytes = lists_bytes(cells, max_lights_per_tile);
        let most = device.limits().max_storage_buffer_binding_size;
        if bytes > most {
            log_every!(
                REPORT_INTERVAL,
                Level::Warn,
                "the volumetric fog's {}×{} columns of cells list {max_lights_per_tile} lights each: {bytes} bytes, \
                 more than the GPU binds ({most}); the mist lit by the ambient light alone",
                cells.x,
                cells.y
            );
        }
        bytes <= most
    }

    /// Records into `encoder` the lighting of the cells, reading `view` and the shadow maps of `maps` (a
    /// [`ShadowPass::maps_group`]), and their blending, both timed by `timer`, then keeps the depths the grid spans
    /// for the next frame: nothing while the fog is off.
    pub(crate) fn record(
        &self,
        encoder: &mut CommandEncoder,
        timer: &mut GpuTimer,
        (view, gbuffer): (&ViewUniform, &GBuffer),
        maps: &wgpu::BindGroup,
    ) {
        if !self.is_enabled {
            return;
        }
        {
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
                label: Some(FOG_PASS),
                timestamp_writes: timer.compute_pass(FOG_PASS),
            });
            let columns = self.columns();
            pass.set_pipeline(&self.light_pipeline);
            pass.set_bind_group(0, view.bind_group(), &[]);
            pass.set_bind_group(GBUFFER_GROUP, gbuffer.bind_group(), &[]);
            pass.set_bind_group(LIGHTS_GROUP, &self.groups.light, &[]);
            pass.set_bind_group(MAPS_GROUP, maps, &[]);
            pass.dispatch_workgroups(columns.x, columns.y, 1);
            pass.set_pipeline(&self.blend_pipeline);
            pass.set_bind_group(BLEND_GROUP, &self.groups.blend[self.written], &[]);
            pass.dispatch_workgroups(columns.x, columns.y, 1);
        }
        encoder.copy_buffer_to_buffer(
            &self.resources.span,
            0,
            &self.resources.previous_span,
            0,
            SPAN_SIZE,
        );
    }

    /// Whether the cells are lit this frame: the light culling lists their columns' lights, the lighting reads them.
    pub(crate) fn is_enabled(&self) -> bool {
        self.is_enabled
    }

    /// Columns across the grid and rows down it: the workgroups of the culling of their lights, of their lighting
    /// and of their blending.
    pub(crate) fn columns(&self) -> UVec2 {
        self.resources.textures.size.truncate()
    }

    /// The depths the frame shows, which the light culling clears then finds.
    pub(crate) fn shown_depths(&self) -> &Buffer {
        &self.resources.shown_depths
    }

    /// The columns' lists of lights, which the light culling fills.
    pub(crate) fn lists(&self) -> &Buffer {
        &self.resources.lists
    }

    /// The grid's settings, bound at `binding`.
    pub(crate) fn grid_entry(&self, binding: u32) -> BindGroupEntry<'_> {
        buffer_binding(binding, &self.resources.grid)
    }

    /// How a shader seen by `visibility` declares the grid's settings at `binding`.
    pub(crate) fn grid_layout_entry(
        binding: u32,
        visibility: ShaderStages,
    ) -> BindGroupLayoutEntry {
        buffer_entry(binding, visibility, BufferBindingType::Uniform, GRID_SIZE)
    }

    /// How the light culling declares the depths the frame shows at `binding`, which it writes.
    pub(crate) fn shown_depths_layout_entry(binding: u32) -> BindGroupLayoutEntry {
        let ty = BufferBindingType::Storage { read_only: false };
        buffer_entry(binding, ShaderStages::COMPUTE, ty, SHOWN_DEPTHS_SIZE)
    }

    /// The depths the grid spans, which the light culling writes, bound at `binding`.
    pub(crate) fn span_entry(&self, binding: u32) -> BindGroupEntry<'_> {
        buffer_binding(binding, &self.resources.span)
    }

    /// How a shader seen by `visibility` declares the depths the grid spans at `binding`, read, or written as the
    /// light culling does.
    pub(crate) fn span_layout_entry(
        binding: u32,
        visibility: ShaderStages,
        is_written: bool,
    ) -> BindGroupLayoutEntry {
        let ty = BufferBindingType::Storage {
            read_only: !is_written,
        };
        buffer_entry(binding, visibility, ty, SPAN_SIZE)
    }

    /// How the lighting declares what it reads of the fog, from binding `first` on (`fog_grid` to `fog_accumulated`
    /// in `shaders/lighting.wgsl`): the grid, the depths it spans, what its cells send.
    pub(crate) fn lighting_layout_entries(first: u32) -> [BindGroupLayoutEntry; 3] {
        let visibility = ShaderStages::FRAGMENT;
        [
            Self::grid_layout_entry(first, visibility),
            Self::span_layout_entry(first + 1, visibility, false),
            sampled_cells_entry(first + 2, visibility),
        ]
    }

    /// What the lighting reads of the fog, from binding `first` on, as
    /// [`lighting_layout_entries`](Self::lighting_layout_entries) declares it.
    pub(crate) fn lighting_entries(&self, first: u32) -> [BindGroupEntry<'_>; 3] {
        [
            self.grid_entry(first),
            self.span_entry(first + 1),
            view_binding(first + 2, &self.resources.textures.accumulated),
        ]
    }
}

/// The share of a cell the sample points of the frame of rank `frame` are moved across it, down it and along the
/// view.
fn jitter(frame: u32) -> Vec3 {
    (DVec3::splat(FIRST_JITTER) + f64::from(frame) * JITTER_STEP)
        .fract_gl()
        .as_vec3()
}

/// Where the top-left corner of the screen `camera` shows stands in a grid of cells of `cell_size_m` anchored to the
/// world's origin, in cells from the corner of the cell holding it: from 0 to 1 across the screen and down it.
fn grid_origin(camera: &CameraView, cell_size_m: Vec2) -> Vec2 {
    let corner = camera
        .inverse_view_projection()
        .project_point3(TOP_LEFT_CLIP);
    let axes = camera.axes();
    let across_and_down = Vec2::new(corner.dot(axes.right), -corner.dot(axes.up));
    (across_and_down / cell_size_m).fract_gl()
}

/// `view` bound at `binding`.
fn view_binding(binding: u32, view: &TextureView) -> BindGroupEntry<'_> {
    BindGroupEntry {
        binding,
        resource: BindingResource::TextureView(view),
    }
}

/// Bytes of the lists of a grid of `cells`, each as long as a tile's of `max_lights_per_tile`: a count, then the
/// lights.
fn lists_bytes(cells: UVec3, max_lights_per_tile: u32) -> BufferAddress {
    BufferAddress::from(cells.x)
        * BufferAddress::from(cells.y)
        * (BufferAddress::from(max_lights_per_tile) + 1)
        * LIST_VALUE_SIZE
}

/// How a shader seen by `visibility` declares cells it samples, at `binding`.
fn sampled_cells_entry(binding: u32, visibility: ShaderStages) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D3,
            multisampled: false,
        },
        count: None,
    }
}

/// How a shader declares cells it writes, at `binding`.
fn written_cells_entry(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::StorageTexture {
            access: StorageTextureAccess::WriteOnly,
            format: CELL_FORMAT,
            view_dimension: TextureViewDimension::D3,
        },
        count: None,
    }
}

/// How the shader lighting the cells declares its group.
fn create_layout(device: &Device) -> BindGroupLayout {
    let compute = ShaderStages::COMPUTE;
    let [lighting, lights, shapes, lists] = lights_layout_entries(
        0,
        compute,
        [
            LIGHT_BUFFERS[0],
            LIGHT_BUFFERS[1],
            LIGHT_BUFFERS[2],
            LightBuffer::Tiles { is_written: false },
        ],
    );
    let [noise, noise_sampler] = FogNoise::layout_entries(FOG_NOISE_BINDING, compute);
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some(FOG_PASS),
        entries: &[
            lighting,
            lights,
            shapes,
            lists,
            GpuFogBuffer::layout_entry(FOG_BINDING, compute),
            ShadowPass::settings_layout_entry(SHADOW_BINDING, compute),
            VolumetricFogPass::grid_layout_entry(GRID_BINDING, compute),
            VolumetricFogPass::span_layout_entry(SPAN_BINDING, compute, false),
            written_cells_entry(LIT_CELLS_BINDING),
            noise,
            noise_sampler,
            GpuAmbientBuffer::layout_entry(AMBIENT_BINDING, compute),
        ],
    })
}

/// How the shader blending the cells declares its group.
fn create_blend_layout(device: &Device) -> BindGroupLayout {
    let compute = ShaderStages::COMPUTE;
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some(FOG_PASS),
        entries: &[
            VolumetricFogPass::grid_layout_entry(BLEND_GRID_BINDING, compute),
            VolumetricFogPass::span_layout_entry(BLEND_SPAN_BINDING, compute, false),
            VolumetricFogPass::span_layout_entry(BLEND_PREVIOUS_SPAN_BINDING, compute, false),
            sampled_cells_entry(BLEND_LIT_CELLS_BINDING, compute),
            sampled_cells_entry(BLEND_PREVIOUS_CELLS_BINDING, compute),
            BindGroupLayoutEntry {
                binding: BLEND_SAMPLER_BINDING,
                visibility: compute,
                ty: BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            written_cells_entry(BLEND_CELLS_BINDING),
            written_cells_entry(BLEND_ACCUMULATED_BINDING),
        ],
    })
}

/// The pipeline running the entry point `entry` of `shader`, binding `bind_groups` from group 0.
fn create_pipeline(
    device: &Device,
    (shader, entry): (&str, &str),
    bind_groups: &[&BindGroupLayout],
) -> ComputePipeline {
    let (shader, layout) = shader_and_layout(device, FOG_PASS, shader, bind_groups);
    device.create_compute_pipeline(&ComputePipelineDescriptor {
        label: Some(FOG_PASS),
        layout: Some(&layout),
        module: &shader,
        entry_point: Some(entry),
        compilation_options: PipelineCompilationOptions::default(),
        cache: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;
    use crate::view_uniform::assert_shader_is_valid;

    #[test]
    fn shaders_compile() {
        assert_shader_is_valid(SHADER);
        assert_shader_is_valid(BLEND_SHADER);
    }

    #[test]
    fn the_grid_s_layout_matches_the_shader() {
        // A `vec3<u32>` and an `f32`, a `vec3<f32>` and a `u32`, three `vec2<f32>` and a `u32`, padded to 16 bytes.
        assert_eq!(GRID_SIZE, 64);
    }

    #[test]
    fn the_bindings_are_the_shaders() {
        let shader = include_str!("shaders/volumetric_fog.wgsl");
        for binding in 0..=AMBIENT_BINDING {
            assert!(
                shader.contains(&format!("@group(2) @binding({binding})")),
                "{binding}"
            );
        }
        assert_eq!(LIGHTS_GROUP, 2);
        assert!(
            include_str!("shaders/shadow_meshes.wgsl").contains(&format!("@group({MAPS_GROUP})"))
        );
        let blend = include_str!("shaders/volumetric_fog_blend.wgsl");
        for binding in 0..=BLEND_ACCUMULATED_BINDING {
            assert!(
                blend.contains(&format!("@group({BLEND_GROUP}) @binding({binding})")),
                "{binding}"
            );
        }
        for (shader, entry) in [(shader, LIGHT_ENTRY), (blend, BLEND_ENTRY)] {
            assert!(shader.contains(&format!("fn {entry}(")));
        }
    }

    #[test]
    fn a_column_s_list_is_as_long_as_a_tile_s() {
        let cells = VolumetricFogQuality::default().cells();
        assert_eq!(lists_bytes(cells, 256), 160 * 90 * 257 * 4);
    }

    #[test]
    fn the_jitter_spreads_the_sample_points_through_their_cells() {
        // Cells repeat: two points near opposite faces of a cell are near each other.
        let apart = |a: Vec3, b: Vec3| {
            let off = (a - b).fract_gl();
            off.min(Vec3::ONE - off).length()
        };
        let jitters: Vec<Vec3> = (0..8).map(jitter).collect();
        for (rank, &first) in jitters.iter().enumerate() {
            assert!(first.cmpge(Vec3::ZERO).all() && first.cmplt(Vec3::ONE).all());
            for &second in &jitters[rank + 1..] {
                assert!(apart(first, second) > 0.2, "{jitters:?}");
            }
        }
    }

    #[test]
    fn the_jitter_stays_spread_after_days_of_frames() {
        let late = u32::MAX - 1;
        let step = (jitter(late + 1) - jitter(late)).as_dvec3() - JITTER_STEP;
        let off = step.fract_gl();
        assert!(off.min(DVec3::ONE - off).max_element() < 1e-6, "{off}");
    }

    #[test]
    fn the_grid_stays_in_place_as_the_camera_pans() {
        let viewport = UVec2::new(1920, 1080);
        let mut camera = Camera::default();
        let view = camera.view(viewport);
        let cell_size_m = view.visible_size_m() / Vec2::new(160.0, 90.0);
        let origin = grid_origin(&view, cell_size_m);
        assert!(origin.cmpge(Vec2::ZERO).all() && origin.cmplt(Vec2::ONE).all());
        // A third of a cell to the right of the screen and a whole one down it: the screen stands a third of a cell
        // farther across the grid, and where it stood down it.
        let axes = view.axes();
        camera.target += (axes.right / 3.0) * cell_size_m.x - axes.up * cell_size_m.y;
        let moved = grid_origin(&camera.view(viewport), cell_size_m);
        let off = (moved - origin - Vec2::new(1.0 / 3.0, 0.0)).fract_gl();
        assert!(
            off.min(Vec2::ONE - off).max_element() < 1e-3,
            "{origin} {moved}"
        );
    }
}
