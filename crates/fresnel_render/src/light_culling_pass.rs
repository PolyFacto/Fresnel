//! Tiled light culling (ADR 0044, ADR 0079): a compute pass listing, for each tile of the screen, the lights whose
//! range reaches what the G-buffer shows there, so that each pixel pays only for those; finding on the way the
//! nearest and farthest depths the frame shows. While the volumetric fog is on (ADR 0080), a second dispatch then
//! finds the depths its grid spans from those, and lists the lights reaching each column of its cells, the same way.
//!
//! What it found (the tiles and the columns touched by more lights than they list, the most lights touching one) comes
//! back to the CPU a few frames later, without waiting, to be reported.

use std::mem::size_of;
use std::time::Duration;

use bytemuck::{Pod, Zeroable};
use fresnel_core::log::Level;
use fresnel_core::{log_every, profile_set};
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupLayout, BindGroupLayoutDescriptor, Buffer,
    BufferAddress, BufferBindingType, BufferDescriptor, BufferUsages, CommandEncoder,
    ComputePassDescriptor, ComputePipeline, ComputePipelineDescriptor, Device,
    PipelineCompilationOptions, ShaderStages,
};

use crate::gbuffer::{GBUFFER_GROUP, GBuffer};
use crate::gpu_lights::{
    GpuLights, LIGHT_TILE_SIZE, LightBuffer, buffer_binding, buffer_entry, lights_entries,
    lights_layout_entries,
};
use crate::gpu_timer::GpuTimer;
use crate::lighting_pass::LIGHTS_GROUP;
use crate::pipeline::shader_and_layout;
use crate::readback::Readback;
use crate::view_uniform::{ViewUniform, with_view};
use crate::volumetric_fog_pass::VolumetricFogPass;

/// The culling shader: a workgroup per tile, reading the G-buffer's depth, or per column of the volumetric fog's
/// cells.
const SHADER: &str = with_view!(
    "shaders/octahedral.wgsl",
    "shaders/gbuffer.wgsl",
    "shaders/light_records.wgsl",
    "shaders/light_tiles.wgsl",
    "shaders/light_reach.wgsl",
    "shaders/fog_grid.wgsl",
    "shaders/fog_light.wgsl",
    "shaders/light_culling.wgsl"
);
/// The shader's entry points: the tiles', the fog columns'.
const TILES_ENTRY: &str = "cull_lights";
const FOG_COLUMNS_ENTRY: &str = "cull_fog_columns";

/// The compute pass culling the lights. Also its name in the GPU timings.
const CULLING_PASS: &str = "render.light_culling";
/// The shader's constant giving the pixels along each side of a tile: [`LIGHT_TILE_SIZE`].
const TILE_SIZE_CONSTANT: &str = "TILE_SIZE";
/// Where the culling's results are bound, after the frame's lights, then the depths the frame shows, then the volumetric
/// fog's grid and the depths it spans (read and written by the fog columns' entry point only).
const STATS_BINDING: u32 = 4;
const SHOWN_DEPTHS_BINDING: u32 = 5;
const FOG_GRID_BINDING: u32 = 6;
const FOG_SPAN_BINDING: u32 = 7;
/// Interval between two warnings about tiles touched by too many lights, which may repeat every frame.
const REPORT_INTERVAL: Duration = Duration::from_secs(5);

/// What the frame's culling found (`CullingStats` in `shaders/light_culling.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
struct CullingStats {
    /// Tiles touched by more lights than they list.
    full_tiles: u32,
    /// The most lights touching a tile.
    most_lights: u32,
    /// Columns of the volumetric fog's cells reached by more lights than they list.
    full_fog_columns: u32,
    /// The most lights reaching a column of the volumetric fog's cells.
    most_fog_column_lights: u32,
}

/// Bytes of the culling's results.
const STATS_SIZE: BufferAddress = size_of::<CullingStats>() as BufferAddress;

/// One of the culling's entry points: its pipeline, how its shader declares its group, and its group.
struct Culling {
    pipeline: ComputePipeline,
    layout: BindGroupLayout,
    /// The frame's lights, the lists written, the results and the depths the frame shows, bound as
    /// [`LIGHTS_GROUP`]: made again whenever the lists' buffer is.
    bind_group: BindGroup,
    /// Whether it lists the volumetric fog's columns' lights, reading its grid and writing the depths it spans.
    reads_grid: bool,
}

/// The culling's pipelines, their bind groups, and the buffer of their results with the ring they come back through.
pub(crate) struct LightCullingPass {
    /// Lists the tiles' lights.
    tiles: Culling,
    /// Lists the lights of the volumetric fog's columns of cells.
    fog_columns: Culling,
    stats: Buffer,
    readback: Readback,
}

impl LightCullingPass {
    /// The pass culling `lights` against the depth of `gbuffer` seen through `view`, and against the columns of
    /// `fog`'s cells.
    pub(crate) fn new(
        device: &Device,
        (view, gbuffer): (&ViewUniform, &GBuffer),
        lights: &GpuLights,
        fog: &VolumetricFogPass,
    ) -> Self {
        let stats = device.create_buffer(&BufferDescriptor {
            label: Some(CULLING_PASS),
            size: STATS_SIZE,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let culling = |entry, reads_grid| {
            let layout = create_layout(device, reads_grid);
            let pipeline =
                create_pipeline(device, &[view.layout(), gbuffer.layout(), &layout], entry);
            let bind_group =
                create_bind_group(device, (&layout, reads_grid), (lights, fog), &stats);
            Culling {
                pipeline,
                layout,
                bind_group,
                reads_grid,
            }
        };
        Self {
            tiles: culling(TILES_ENTRY, false),
            fog_columns: culling(FOG_COLUMNS_ENTRY, true),
            stats,
            readback: Readback::new(device, CULLING_PASS, STATS_SIZE),
        }
    }

    /// Reads `lights` and `fog`, whose buffers were made again.
    pub(crate) fn bind(&mut self, device: &Device, lights: &GpuLights, fog: &VolumetricFogPass) {
        for culling in [&mut self.tiles, &mut self.fog_columns] {
            culling.bind_group = create_bind_group(
                device,
                (&culling.layout, culling.reads_grid),
                (lights, fog),
                &self.stats,
            );
        }
    }

    /// Records into `encoder` the culling of the frame's lights, a workgroup per tile of `lights`, then, while the
    /// volumetric fog is on, a workgroup per column of `fog`'s cells, then the sending back of what it found.
    pub(crate) fn record(
        &mut self,
        encoder: &mut CommandEncoder,
        timer: &mut GpuTimer,
        (view, gbuffer): (&ViewUniform, &GBuffer),
        (lights, fog): (&GpuLights, &VolumetricFogPass),
    ) {
        encoder.clear_buffer(&self.stats, 0, None);
        encoder.clear_buffer(fog.shown_depths(), 0, None);
        {
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
                label: Some(CULLING_PASS),
                timestamp_writes: timer.compute_pass(CULLING_PASS),
            });
            pass.set_bind_group(0, view.bind_group(), &[]);
            pass.set_bind_group(GBUFFER_GROUP, gbuffer.bind_group(), &[]);
            let tiles = lights.tile_grid();
            let columns = fog.columns();
            let dispatches = [
                (&self.tiles, tiles, true),
                (&self.fog_columns, columns, fog.is_enabled()),
            ];
            for (culling, workgroups, is_needed) in dispatches {
                if is_needed {
                    pass.set_pipeline(&culling.pipeline);
                    pass.set_bind_group(LIGHTS_GROUP, &culling.bind_group, &[]);
                    pass.dispatch_workgroups(workgroups.x, workgroups.y, 1);
                }
            }
        }
        self.readback.send(encoder, &self.stats, STATS_SIZE);
    }

    /// Reports what the culling of the frames the GPU has finished found (the device must have been polled): the
    /// latest as the counters `render.light_tiles_full`, `render.lights_per_tile_max`,
    /// `render.fog_columns_full` and `render.lights_per_fog_column_max`, and a warning when tiles or columns were
    /// touched by more lights than they list, `max_lights_per_tile`.
    pub(crate) fn read_back(&mut self, max_lights_per_tile: u32) {
        let mut latest = None;
        self.readback.receive(|_, bytes| {
            if let Some(bytes) = bytes {
                latest = Some(bytemuck::pod_read_unaligned::<CullingStats>(
                    &bytes[..size_of::<CullingStats>()],
                ));
            }
        });
        let Some(stats) = latest else {
            return;
        };
        profile_set!("render.light_tiles_full", u64::from(stats.full_tiles));
        profile_set!("render.lights_per_tile_max", u64::from(stats.most_lights));
        profile_set!("render.fog_columns_full", u64::from(stats.full_fog_columns));
        profile_set!(
            "render.lights_per_fog_column_max",
            u64::from(stats.most_fog_column_lights)
        );
        for (full, most, what) in [
            (stats.full_tiles, stats.most_lights, "tiles of the screen"),
            (
                stats.full_fog_columns,
                stats.most_fog_column_lights,
                "columns of the volumetric fog's cells",
            ),
        ] {
            if full > 0 {
                log_every!(
                    REPORT_INTERVAL,
                    Level::Warn,
                    "{full} {what} touched by more than {max_lights_per_tile} lights (up to {most}): the \
                     brightest {max_lights_per_tile} light each, `LightCulling::max_lights_per_tile`"
                );
            }
        }
    }
}

/// The frame's lights the culling shader reads and writes, from binding 0 on (`shaders/light_culling.wgsl`): the
/// lights' bounding spheres, their shapes (read for area lights only), and the tiles' lists it writes.
const LIGHT_BUFFERS: [LightBuffer; 4] = [
    LightBuffer::Lighting,
    LightBuffer::Spheres,
    LightBuffer::Shapes,
    LightBuffer::Tiles { is_written: true },
];

/// How the culling shader declares the frame's lights, the lists written, its results and the depths the frame
/// shows; and the volumetric fog's grid and the depths it spans if `reads_grid`.
fn create_layout(device: &Device, reads_grid: bool) -> BindGroupLayout {
    let compute = ShaderStages::COMPUTE;
    let read_write = BufferBindingType::Storage { read_only: false };
    let [lighting, spheres, shapes, lists] = lights_layout_entries(0, compute, LIGHT_BUFFERS);
    let mut entries = vec![
        lighting,
        spheres,
        shapes,
        lists,
        buffer_entry(STATS_BINDING, compute, read_write, STATS_SIZE),
        VolumetricFogPass::shown_depths_layout_entry(SHOWN_DEPTHS_BINDING),
    ];
    if reads_grid {
        entries.extend([
            VolumetricFogPass::grid_layout_entry(FOG_GRID_BINDING, compute),
            VolumetricFogPass::span_layout_entry(FOG_SPAN_BINDING, compute, true),
        ]);
    }
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some(CULLING_PASS),
        entries: &entries,
    })
}

/// The bind group giving `lights`, `stats` and the depths `fog` gives to the culling shader declaring `layout`, with
/// the tiles' lists of `lights`; or, `reads_grid`, `fog`'s columns' lists, its grid and the depths it spans.
fn create_bind_group(
    device: &Device,
    (layout, reads_grid): (&BindGroupLayout, bool),
    (lights, fog): (&GpuLights, &VolumetricFogPass),
    stats: &Buffer,
) -> BindGroup {
    let [lighting, spheres, shapes, tiles] = lights_entries(0, lights, LIGHT_BUFFERS);
    let lists = if reads_grid {
        buffer_binding(tiles.binding, fog.lists())
    } else {
        tiles
    };
    let mut entries = vec![
        lighting,
        spheres,
        shapes,
        lists,
        buffer_binding(STATS_BINDING, stats),
        buffer_binding(SHOWN_DEPTHS_BINDING, fog.shown_depths()),
    ];
    if reads_grid {
        entries.extend([
            fog.grid_entry(FOG_GRID_BINDING),
            fog.span_entry(FOG_SPAN_BINDING),
        ]);
    }
    device.create_bind_group(&BindGroupDescriptor {
        label: Some(CULLING_PASS),
        layout,
        entries: &entries,
    })
}

/// The culling pipeline running `entry`, binding `bind_groups` from group 0, its tiles of [`LIGHT_TILE_SIZE`] pixels
/// a side.
fn create_pipeline(
    device: &Device,
    bind_groups: &[&BindGroupLayout],
    entry: &str,
) -> ComputePipeline {
    let (shader, layout) = shader_and_layout(device, CULLING_PASS, SHADER, bind_groups);
    device.create_compute_pipeline(&ComputePipelineDescriptor {
        label: Some(CULLING_PASS),
        layout: Some(&layout),
        module: &shader,
        entry_point: Some(entry),
        compilation_options: PipelineCompilationOptions {
            constants: &[(TILE_SIZE_CONSTANT, f64::from(LIGHT_TILE_SIZE))],
            // The tile's depths and masks start at zero (`shaders/light_culling.wgsl`).
            zero_initialize_workgroup_memory: true,
        },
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
    fn stats_layout_matches_the_shader() {
        // Four `atomic<u32>`.
        assert_eq!(STATS_SIZE, 16);
    }

    #[test]
    fn the_bindings_are_the_shader_s() {
        let shader = include_str!("shaders/light_culling.wgsl");
        for binding in [
            STATS_BINDING,
            SHOWN_DEPTHS_BINDING,
            FOG_GRID_BINDING,
            FOG_SPAN_BINDING,
        ] {
            assert!(shader.contains(&format!("@group(2) @binding({binding})")));
        }
        for entry in [TILES_ENTRY, FOG_COLUMNS_ENTRY] {
            assert!(shader.contains(&format!("fn {entry}(")));
        }
    }
}
