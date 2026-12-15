//! Runs a compute shader at points of the world, for the tests comparing what the GPU blends at each point with the
//! engine's Rust: the fog (`gpu_fog/shader_check.rs`), the ambient light (`gpu_ambient/shader_check.rs`).

use fresnel_core::math::{Vec3, Vec4};
use wgpu::util::{BufferInitDescriptor, DeviceExt};
use wgpu::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
    BufferBindingType, BufferDescriptor, BufferUsages, CommandEncoderDescriptor,
    ComputePassDescriptor, ComputePipelineDescriptor, Device, MapMode, PipelineCompilationOptions,
    PipelineLayoutDescriptor, PollType, Queue, ShaderModuleDescriptor, ShaderSource, ShaderStages,
};

use crate::gpu_lights::{buffer_binding, buffer_entry};

/// Where a [`PointsShader`] binds, in its group 0, its uniform, the points (`array<vec4<f32>>` in storage, read) and
/// what it writes for them (`array<vec4<f32>>` in storage, [`PointsShader::vectors_per_point`] a point); what else
/// it reads follows from [`FIRST_FREE_BINDING`].
const UNIFORM_BINDING: u32 = 0;
const POINTS_BINDING: u32 = 1;
const WRITTEN_BINDING: u32 = 2;
pub(crate) const FIRST_FREE_BINDING: u32 = 3;
/// Invocations of a workgroup of a [`PointsShader`], each handling the point of its `global_invocation_id.x`.
const WORKGROUP_SIZE: u32 = 64;

/// A compute shader run at points, and what it reads.
pub(crate) struct PointsShader<'a> {
    /// Its WGSL source.
    pub(crate) source: &'a str,
    /// Its entry point, of `@workgroup_size(64)`.
    pub(crate) entry: &'a str,
    /// The bytes of the uniform it reads.
    pub(crate) uniform: &'a [u8],
    /// Vectors it writes a point.
    pub(crate) vectors_per_point: usize,
    /// What else its group declares, from [`FIRST_FREE_BINDING`] on, and what is bound there.
    pub(crate) reads: Vec<(BindGroupLayoutEntry, BindGroupEntry<'a>)>,
}

impl PointsShader<'_> {
    /// What it writes at each of `points`: [`vectors_per_point`](Self::vectors_per_point) vectors each. Its group is
    /// laid out in full: an entry point not reading a binding still binds it.
    pub(crate) fn run(self, device: &Device, queue: &Queue, points: &[Vec4]) -> Vec<Vec4> {
        let module = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("test.points_shader"),
            source: ShaderSource::Wgsl(self.source.into()),
        });
        let compute = ShaderStages::COMPUTE;
        let storage = |binding, read_only| {
            buffer_entry(
                binding,
                compute,
                BufferBindingType::Storage { read_only },
                0,
            )
        };
        let buffer = |label, contents, usage| {
            device.create_buffer_init(&BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            })
        };
        let uniform = buffer("test.uniform", self.uniform, BufferUsages::UNIFORM);
        let input = buffer(
            "test.points",
            bytemuck::cast_slice(points),
            BufferUsages::STORAGE,
        );
        let size = (points.len() * self.vectors_per_point * size_of::<Vec4>()) as u64;
        let sized = |label, usage| {
            device.create_buffer(&BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let written = sized(
            "test.written",
            BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        );
        let readback = sized(
            "test.readback",
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        );
        let (read_layouts, read_entries): (Vec<_>, Vec<_>) = self.reads.into_iter().unzip();
        let mut layout_entries = vec![
            buffer_entry(UNIFORM_BINDING, compute, BufferBindingType::Uniform, 0),
            storage(POINTS_BINDING, true),
            storage(WRITTEN_BINDING, false),
        ];
        layout_entries.extend(read_layouts);
        let group_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("test.points_shader"),
            entries: &layout_entries,
        });
        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("test.points_shader"),
            bind_group_layouts: &[Some(&group_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("test.points_shader"),
            layout: Some(&layout),
            module: &module,
            entry_point: Some(self.entry),
            compilation_options: PipelineCompilationOptions::default(),
            cache: None,
        });
        let mut entries = vec![
            buffer_binding(UNIFORM_BINDING, &uniform),
            buffer_binding(POINTS_BINDING, &input),
            buffer_binding(WRITTEN_BINDING, &written),
        ];
        entries.extend(read_entries);
        let bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("test.points_shader"),
            layout: &group_layout,
            entries: &entries,
        });
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            let count = u32::try_from(points.len()).expect("some thousands of points");
            pass.dispatch_workgroups(count.div_ceil(WORKGROUP_SIZE), 1, 1);
        }
        encoder.copy_buffer_to_buffer(&written, 0, &readback, 0, size);
        queue.submit([encoder.finish()]);
        readback.slice(..).map_async(MapMode::Read, |result| {
            result.expect("the readback buffer maps");
        });
        device
            .poll(PollType::wait_indefinitely())
            .expect("the GPU finishes");
        let mapped = readback
            .slice(..)
            .get_mapped_range()
            .expect("the readback buffer is mapped");
        bytemuck::cast_slice(&mapped).to_vec()
    }
}

/// Points all around volumes standing within a few meters of the origin, inside, across their margins and beyond: a
/// grid off their centers.
pub(crate) fn points_around_the_origin() -> Vec<Vec4> {
    const STEPS: [i32; 2] = [-9, 9];
    const SPACING_M: f32 = 0.43;
    let mut points = Vec::new();
    for x in STEPS[0]..=STEPS[1] {
        for y in STEPS[0]..=STEPS[1] {
            for z in -4..=6 {
                let at = Vec3::new(x as f32, y as f32, z as f32) * SPACING_M + 0.01;
                points.push(at.extend(0.0));
            }
        }
    }
    points
}
