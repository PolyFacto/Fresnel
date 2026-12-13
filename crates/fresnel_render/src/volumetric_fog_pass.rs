//! The volumetric fog (ADR 0080): the light the mist of the [`Fog`](crate::Fog) volumes scatters towards the camera,
//! found in a grid of cells over the view (`shaders/fog_grid.wgsl`), at the [`VolumetricFogQuality`] the player chose.
//!
//! Each frame, after the light culling (which finds the depths the frame shows, the grid's span, and lists the
//! lights reaching each column of cells) and the shadow maps, one compute pass (`shaders/volumetric_fog.wgsl`), a
//! workgroup per column, lights each cell, blends it with the previous frame's cells found where they stood, then
//! accumulates the slices towards the camera. The lighting reads both, in place of the height fog's closed form
//! (`shaders/lighting.wgsl`). The cells alternate between two textures: one frame writes the one the previous frame
//! read.

use std::mem::size_of;
use std::time::Duration;

use bytemuck::{Pod, Zeroable};
use fresnel_core::log::Level;
use fresnel_core::math::{UVec2, UVec3, Vec2};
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
use crate::gbuffer::{GBUFFER_GROUP, GBuffer};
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
/// The fog's shader: a workgroup per column of cells, reading the frame's lights, its fog and the shadow maps.
const SHADER: &str = with_view!(
    "shaders/octahedral.wgsl",
    "shaders/gbuffer.wgsl",
    "shaders/light_tiles.wgsl",
    "shaders/light_reach.wgsl",
    "shaders/fog_density.wgsl",
    "shaders/fog_grid.wgsl",
    "shaders/shadow_settings.wgsl",
    "shaders/shadow_meshes.wgsl",
    "shaders/volumetric_fog.wgsl"
);
/// Where the fog's shader binds the shadow maps (`shaders/shadow_meshes.wgsl`), after its own group.
const MAPS_GROUP: u32 = LIGHTS_GROUP + 1;
/// The cells' format: half floats, as the light buffer's values (exposed) and a meter's extinction need.
const CELL_FORMAT: TextureFormat = TextureFormat::Rgba16Float;
/// Interval between two warnings about a grid too large for the GPU, which may repeat every frame.
const REPORT_INTERVAL: Duration = Duration::from_secs(5);
/// What the frame's jitter grows by each frame, modulo 1: the golden ratio's fraction, which spreads the sample
/// points of any run of frames evenly along their slices (Roberts' sequence).
const JITTER_STEP: f32 = 0.618_034;
/// Where the jitter starts: the slices' middles.
const FIRST_JITTER: f32 = 0.5;

/// The fog's shader's bindings in its group (`shaders/volumetric_fog.wgsl`): the frame's lighting, lights and shapes
/// from 0, then these.
const LISTS_BINDING: u32 = 3;
const FOG_BINDING: u32 = 4;
const SHADOW_BINDING: u32 = 5;
const GRID_BINDING: u32 = 6;
const SHOWN_DEPTHS_BINDING: u32 = 7;
const PREVIOUS_DEPTHS_BINDING: u32 = 8;
const PREVIOUS_CELLS_BINDING: u32 = 9;
const SAMPLER_BINDING: u32 = 10;
const CELLS_BINDING: u32 = 11;
const ACCUMULATED_BINDING: u32 = 12;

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
    /// Columns, rows and slices.
    cells: UVec3,
    /// The share of a slice the frame's sample points are moved along the view.
    jitter: f32,
    /// Meters a cell spans across the screen and up it.
    cell_size_m: Vec2,
    /// What turns the previous frame's exposed light into this frame's.
    history_scale: f32,
    /// 1 when the previous frame's cells hold the fog.
    has_history: u32,
    /// 1 when the grid is lit this frame.
    is_enabled: u32,
    /// Rounds the size up to a multiple of 16 bytes, as uniform buffers need.
    padding: [u32; 3],
}

/// Bytes of the grid in its buffer.
const GRID_SIZE: BufferAddress = size_of::<GpuFogGrid>() as BufferAddress;
/// Bytes of the depths the frame shows (`ShownDepths` in `shaders/fog_grid.wgsl`): two `u32`.
const SHOWN_DEPTHS_SIZE: BufferAddress = 2 * size_of::<u32>() as BufferAddress;
/// Bytes of a value of the columns' lists (a count or a light's index).
const LIST_VALUE_SIZE: BufferAddress = size_of::<u32>() as BufferAddress;

/// The cells on the GPU: two textures, one written by each frame, which the next reads; and what reaches the camera
/// down to each slice.
struct GridTextures {
    /// Columns, rows and slices.
    size: UVec3,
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

/// What the fog's shader reads besides its own: the frame's lights, its fog, the shadows' settings.
pub(crate) struct FogInputs<'a> {
    pub(crate) lights: &'a GpuLights,
    pub(crate) fog: &'a GpuFogBuffer,
    pub(crate) shadows: &'a ShadowPass,
}

/// What the fog's shader binds of its own: its buffers, its cells, its sampler.
struct FogResources {
    layout: BindGroupLayout,
    sampler: Sampler,
    /// The grid's settings (`GpuFogGrid`).
    grid: Buffer,
    /// The depths this frame shows, which the light culling finds, and the previous frame's, copied after the
    /// cells are lit.
    shown_depths: Buffer,
    previous_depths: Buffer,
    /// The columns' lists of lights, which the light culling fills.
    lists: Buffer,
    /// Bytes of [`lists`](Self::lists).
    list_bytes: BufferAddress,
    textures: GridTextures,
}

impl FogResources {
    /// The group writing the cells of texture `written` and reading the other, with `inputs`.
    fn group(&self, device: &Device, inputs: &FogInputs<'_>, written: usize) -> BindGroup {
        let [lighting, lights, shapes] = lights_entries(0, inputs.lights, LIGHT_BUFFERS);
        let view = |binding, view| BindGroupEntry {
            binding,
            resource: BindingResource::TextureView(view),
        };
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
                buffer_binding(SHOWN_DEPTHS_BINDING, &self.shown_depths),
                buffer_binding(PREVIOUS_DEPTHS_BINDING, &self.previous_depths),
                view(PREVIOUS_CELLS_BINDING, &self.textures.cells[1 - written]),
                BindGroupEntry {
                    binding: SAMPLER_BINDING,
                    resource: BindingResource::Sampler(&self.sampler),
                },
                view(CELLS_BINDING, &self.textures.cells[written]),
                view(ACCUMULATED_BINDING, &self.textures.accumulated),
            ],
        })
    }

    /// Both groups, one writing each texture of cells.
    fn groups(&self, device: &Device, inputs: &FogInputs<'_>) -> [BindGroup; 2] {
        [0, 1].map(|written| self.group(device, inputs, written))
    }
}

/// The volumetric fog's pipeline, its grid and cells, and what the light culling fills for it.
pub(crate) struct VolumetricFogPass {
    pipeline: ComputePipeline,
    resources: FogResources,
    /// For each of the two textures of cells, the group writing it and reading the other.
    groups: [BindGroup; 2],
    /// The texture of cells this frame writes.
    written: usize,
    /// Frames lit, for the jitter.
    frame: u32,
    /// Whether the cells are lit this frame.
    is_enabled: bool,
    /// The previous frame's exposure, which its cells' light was multiplied by.
    previous_exposure: f32,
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
        let depths = BufferUsages::STORAGE | BufferUsages::COPY_SRC;
        let shown_depths = buffer(
            "render.volumetric_fog.shown_depths",
            SHOWN_DEPTHS_SIZE,
            depths,
        );
        let previous_depths = buffer(
            "render.volumetric_fog.previous_depths",
            SHOWN_DEPTHS_SIZE,
            depths,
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
            grid,
            shown_depths,
            previous_depths,
            lists,
            list_bytes,
        };
        Self {
            pipeline: create_pipeline(
                device,
                &[view.layout(), gbuffer.layout(), &resources.layout, maps],
            ),
            groups: resources.groups(device, inputs),
            resources,
            written: 0,
            frame: 0,
            is_enabled: false,
            previous_exposure: 1.0,
        }
    }

    /// Reads `inputs`, whose buffers were made again, or its own cells and lists, made again by
    /// [`prepare`](Self::prepare).
    pub(crate) fn bind(&mut self, device: &Device, inputs: &FogInputs<'_>) {
        self.groups = self.resources.groups(device, inputs);
    }

    /// Sets the grid of `frame`: makes the cells again when their count changes and the columns' lists when their
    /// length does, and moves the sample points along the view. Returns whether it made something again, in which
    /// case the passes reading it must bind it again.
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
            .map(VolumetricFogQuality::cells)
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
        let grid = GpuFogGrid {
            cells: size,
            jitter: (FIRST_JITTER + self.frame as f32 * JITTER_STEP).fract(),
            cell_size_m: frame.camera.visible_size_m() / size.truncate().as_vec2(),
            history_scale: frame.exposure / self.previous_exposure,
            has_history: u32::from(has_history && self.is_enabled),
            is_enabled: u32::from(self.is_enabled),
            padding: [0; 3],
        };
        queue.write_buffer(&self.resources.grid, 0, bytemuck::bytes_of(&grid));
        self.previous_exposure = frame.exposure;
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

    /// Records into `encoder` the lighting of the cells, timed by `timer`, reading `view` and the shadow maps of
    /// `maps` (a [`ShadowPass::maps_group`]), then keeps the depths the frame shows for the next: nothing while the
    /// fog is off.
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
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, view.bind_group(), &[]);
            pass.set_bind_group(GBUFFER_GROUP, gbuffer.bind_group(), &[]);
            pass.set_bind_group(LIGHTS_GROUP, &self.groups[self.written], &[]);
            pass.set_bind_group(MAPS_GROUP, maps, &[]);
            let columns = self.columns();
            pass.dispatch_workgroups(columns.x, columns.y, 1);
        }
        encoder.copy_buffer_to_buffer(
            &self.resources.shown_depths,
            0,
            &self.resources.previous_depths,
            0,
            SHOWN_DEPTHS_SIZE,
        );
    }

    /// Whether the cells are lit this frame: the light culling lists their columns' lights, the lighting reads them.
    pub(crate) fn is_enabled(&self) -> bool {
        self.is_enabled
    }

    /// Columns across the screen and rows down it: the workgroups of the culling of their lights and of their
    /// lighting.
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

    /// How a shader seen by `visibility` declares the depths the frame shows at `binding`, read, or written as the
    /// light culling does.
    pub(crate) fn shown_depths_layout_entry(
        binding: u32,
        visibility: ShaderStages,
        is_written: bool,
    ) -> BindGroupLayoutEntry {
        let ty = BufferBindingType::Storage {
            read_only: !is_written,
        };
        buffer_entry(binding, visibility, ty, SHOWN_DEPTHS_SIZE)
    }

    /// How the lighting declares what it reads of the fog, from binding `first` on (`fog_grid` to `fog_accumulated`
    /// in `shaders/lighting.wgsl`): the grid, the depths the frame shows, the cells and what they send.
    pub(crate) fn lighting_layout_entries(first: u32) -> [BindGroupLayoutEntry; 4] {
        let visibility = ShaderStages::FRAGMENT;
        [
            Self::grid_layout_entry(first, visibility),
            Self::shown_depths_layout_entry(first + 1, visibility, false),
            sampled_cells_entry(first + 2, visibility),
            sampled_cells_entry(first + 3, visibility),
        ]
    }

    /// What the lighting reads of the fog when the cells of texture `written` were written, from binding `first` on,
    /// as [`lighting_layout_entries`](Self::lighting_layout_entries) declares it.
    pub(crate) fn lighting_entries(&self, first: u32, written: usize) -> [BindGroupEntry<'_>; 4] {
        [
            self.grid_entry(first),
            buffer_binding(first + 1, &self.resources.shown_depths),
            BindGroupEntry {
                binding: first + 2,
                resource: BindingResource::TextureView(&self.resources.textures.cells[written]),
            },
            BindGroupEntry {
                binding: first + 3,
                resource: BindingResource::TextureView(&self.resources.textures.accumulated),
            },
        ]
    }

    /// The texture of cells this frame writes, which the lighting reads.
    pub(crate) fn written(&self) -> usize {
        self.written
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

/// How the fog's shader declares its group.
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
    let written = |binding| BindGroupLayoutEntry {
        binding,
        visibility: compute,
        ty: BindingType::StorageTexture {
            access: StorageTextureAccess::WriteOnly,
            format: CELL_FORMAT,
            view_dimension: TextureViewDimension::D3,
        },
        count: None,
    };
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
            VolumetricFogPass::shown_depths_layout_entry(SHOWN_DEPTHS_BINDING, compute, false),
            VolumetricFogPass::shown_depths_layout_entry(PREVIOUS_DEPTHS_BINDING, compute, false),
            sampled_cells_entry(PREVIOUS_CELLS_BINDING, compute),
            BindGroupLayoutEntry {
                binding: SAMPLER_BINDING,
                visibility: compute,
                ty: BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            written(CELLS_BINDING),
            written(ACCUMULATED_BINDING),
        ],
    })
}

/// The fog's pipeline, binding `bind_groups` from group 0.
fn create_pipeline(device: &Device, bind_groups: &[&BindGroupLayout]) -> ComputePipeline {
    let (shader, layout) = shader_and_layout(device, FOG_PASS, SHADER, bind_groups);
    device.create_compute_pipeline(&ComputePipelineDescriptor {
        label: Some(FOG_PASS),
        layout: Some(&layout),
        module: &shader,
        entry_point: Some("light_cells"),
        compilation_options: PipelineCompilationOptions::default(),
        cache: None,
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
    fn the_grid_s_layout_matches_the_shader() {
        // A `vec3<u32>` and an `f32`, a `vec2<f32>`, an `f32` and two `u32`, padded to 16 bytes.
        assert_eq!(GRID_SIZE, 48);
    }

    #[test]
    fn the_bindings_are_the_shader_s() {
        let shader = include_str!("shaders/volumetric_fog.wgsl");
        for binding in 0..=ACCUMULATED_BINDING {
            assert!(
                shader.contains(&format!("@group(2) @binding({binding})")),
                "{binding}"
            );
        }
        assert_eq!(LIGHTS_GROUP, 2);
        assert!(
            include_str!("shaders/shadow_meshes.wgsl").contains(&format!("@group({MAPS_GROUP})"))
        );
    }

    #[test]
    fn a_column_s_list_is_as_long_as_a_tile_s() {
        let cells = VolumetricFogQuality::default().cells();
        assert_eq!(lists_bytes(cells, 256), 160 * 90 * 257 * 4);
    }

    #[test]
    fn the_jitter_spreads_the_sample_points_along_their_slices() {
        let mut jitters: Vec<f32> = (0..8)
            .map(|frame| (FIRST_JITTER + frame as f32 * JITTER_STEP).fract())
            .collect();
        jitters.sort_by(f32::total_cmp);
        for pair in jitters.windows(2) {
            assert!(pair[1] - pair[0] > 0.05, "{jitters:?}");
        }
    }
}
