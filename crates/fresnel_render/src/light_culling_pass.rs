//! Tiled light culling (ADR 0044, ADR 0079): a compute pass listing, for each tile of the screen, the lights whose
//! range reaches what the G-buffer shows there, so that each pixel pays only for those.
//!
//! What it found (the tiles touched by more lights than they list, the most lights touching a tile) comes back to
//! the CPU a few frames later, without waiting, to be reported.

use std::mem::size_of;
use std::time::Duration;

use bytemuck::{Pod, Zeroable};
use fresnel_core::log::Level;
use fresnel_core::{log_every, profile_set};
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    Buffer, BufferAddress, BufferBindingType, BufferDescriptor, BufferUsages, CommandEncoder,
    ComputePassDescriptor, ComputePipeline, ComputePipelineDescriptor, Device,
    PipelineCompilationOptions, ShaderStages,
};

use crate::gbuffer::{GBUFFER_GROUP, GBuffer};
use crate::gpu_lights::{
    GpuLights, LIGHT_TILE_SIZE, LightBuffer, buffer_entry, lights_entries, lights_layout_entries,
};
use crate::gpu_timer::GpuTimer;
use crate::lighting_pass::LIGHTS_GROUP;
use crate::pipeline::shader_and_layout;
use crate::readback::Readback;
use crate::view_uniform::{ViewUniform, with_view};

/// The culling shader: a workgroup per tile, reading the G-buffer's depth.
const SHADER: &str = with_view!(
    "shaders/octahedral.wgsl",
    "shaders/gbuffer.wgsl",
    "shaders/light_tiles.wgsl",
    "shaders/light_culling.wgsl"
);

/// The compute pass culling the lights. Also its name in the GPU timings.
const CULLING_PASS: &str = "render.light_culling";
/// The shader's constant giving the pixels along each side of a tile: [`LIGHT_TILE_SIZE`].
const TILE_SIZE_CONSTANT: &str = "TILE_SIZE";
/// Where the culling's results are bound, after the frame's lights.
const STATS_BINDING: u32 = 4;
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
}

/// Bytes of the culling's results.
const STATS_SIZE: BufferAddress = size_of::<CullingStats>() as BufferAddress;

/// The culling pipeline, its bind group, and the buffer of its results with the ring they come back through.
pub(crate) struct LightCullingPass {
    pipeline: ComputePipeline,
    layout: BindGroupLayout,
    /// The frame's lights and the results, bound as [`LIGHTS_GROUP`]: made again whenever the lights' buffers
    /// are.
    bind_group: BindGroup,
    stats: Buffer,
    readback: Readback,
}

impl LightCullingPass {
    /// The pass culling `lights` against the depth of `gbuffer` seen through `view`.
    pub(crate) fn new(
        device: &Device,
        view: &ViewUniform,
        gbuffer: &GBuffer,
        lights: &GpuLights,
    ) -> Self {
        let layout = create_layout(device);
        let stats = device.create_buffer(&BufferDescriptor {
            label: Some(CULLING_PASS),
            size: STATS_SIZE,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline: create_pipeline(device, &[view.layout(), gbuffer.layout(), &layout]),
            bind_group: create_bind_group(device, &layout, lights, &stats),
            layout,
            stats,
            readback: Readback::new(device, CULLING_PASS, STATS_SIZE),
        }
    }

    /// Reads `lights`, whose buffers were made again.
    pub(crate) fn bind(&mut self, device: &Device, lights: &GpuLights) {
        self.bind_group = create_bind_group(device, &self.layout, lights, &self.stats);
    }

    /// Records into `encoder` the culling of the frame's lights, a workgroup per tile of `lights`, then the
    /// sending back of what it found.
    pub(crate) fn record(
        &mut self,
        encoder: &mut CommandEncoder,
        timer: &mut GpuTimer,
        view: &ViewUniform,
        gbuffer: &GBuffer,
        lights: &GpuLights,
    ) {
        encoder.clear_buffer(&self.stats, 0, None);
        {
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
                label: Some(CULLING_PASS),
                timestamp_writes: timer.compute_pass(CULLING_PASS),
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, view.bind_group(), &[]);
            pass.set_bind_group(GBUFFER_GROUP, gbuffer.bind_group(), &[]);
            pass.set_bind_group(LIGHTS_GROUP, &self.bind_group, &[]);
            let tiles = lights.tile_grid();
            pass.dispatch_workgroups(tiles.x, tiles.y, 1);
        }
        self.readback.send(encoder, &self.stats, STATS_SIZE);
    }

    /// Reports what the culling of the frames the GPU has finished found (the device must have been polled): the
    /// latest as the counters `render.light_tiles_full` and `render.lights_per_tile_max`, and a warning when tiles
    /// were touched by more lights than they list, `max_lights_per_tile`.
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
        if stats.full_tiles > 0 {
            log_every!(
                REPORT_INTERVAL,
                Level::Warn,
                "{} tiles of the screen touched by more than {max_lights_per_tile} lights (up to {}): the \
                 brightest {max_lights_per_tile} light each, `LightCulling::max_lights_per_tile`",
                stats.full_tiles,
                stats.most_lights
            );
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

/// How the culling shader declares the frame's lights, the tiles' lists written, and its results.
fn create_layout(device: &Device) -> BindGroupLayout {
    let read_write = BufferBindingType::Storage { read_only: false };
    let [lighting, spheres, shapes, tiles] =
        lights_layout_entries(0, ShaderStages::COMPUTE, LIGHT_BUFFERS);
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some(CULLING_PASS),
        entries: &[
            lighting,
            spheres,
            shapes,
            tiles,
            buffer_entry(STATS_BINDING, ShaderStages::COMPUTE, read_write, STATS_SIZE),
        ],
    })
}

/// The bind group giving `lights` and `stats` to the culling shader.
fn create_bind_group(
    device: &Device,
    layout: &BindGroupLayout,
    lights: &GpuLights,
    stats: &Buffer,
) -> BindGroup {
    let [lighting, spheres, shapes, tiles] = lights_entries(0, lights, LIGHT_BUFFERS);
    device.create_bind_group(&BindGroupDescriptor {
        label: Some(CULLING_PASS),
        layout,
        entries: &[
            lighting,
            spheres,
            shapes,
            tiles,
            BindGroupEntry {
                binding: STATS_BINDING,
                resource: stats.as_entire_binding(),
            },
        ],
    })
}

/// The culling pipeline, binding `bind_groups` from group 0, its tiles of [`LIGHT_TILE_SIZE`] pixels a side.
fn create_pipeline(device: &Device, bind_groups: &[&BindGroupLayout]) -> ComputePipeline {
    let (shader, layout) = shader_and_layout(device, CULLING_PASS, SHADER, bind_groups);
    device.create_compute_pipeline(&ComputePipelineDescriptor {
        label: Some(CULLING_PASS),
        layout: Some(&layout),
        module: &shader,
        entry_point: Some("cull_lights"),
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
        // Two `atomic<u32>`.
        assert_eq!(STATS_SIZE, 8);
    }
}
