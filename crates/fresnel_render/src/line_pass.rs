//! Draws the [`DebugLines`](crate::DebugLines) segments over the frame.

use std::mem::size_of;
use std::time::Duration;

use fresnel_core::log::Level;
use fresnel_core::{debug, log_every, profile_set};
use wgpu::{
    BufferAddress, BufferDescriptor, BufferUsages, ColorTargetState, ColorWrites, Device,
    FragmentState, MultisampleState, PipelineCompilationOptions, PipelineLayoutDescriptor,
    PrimitiveState, PrimitiveTopology, Queue, RenderPass, RenderPipeline, RenderPipelineDescriptor,
    ShaderModuleDescriptor, ShaderSource, TextureFormat, VertexBufferLayout, VertexState,
    VertexStepMode, vertex_attr_array,
};

use crate::debug_lines::LineVertex;
use crate::view_uniform::ViewUniform;

/// The line shader: flat colored segments of the world.
const SHADER: &str = include_str!("shaders/debug_lines.wgsl");

/// Segment ends the vertex buffer holds at first: a thousand segments, enough for a grid and a few gizmos.
const INITIAL_VERTEX_CAPACITY: usize = 2048;

/// Interval between two warnings that the segments do not fit in the GPU's largest buffer, which may repeat
/// every frame.
const OVERFLOW_REPORT_INTERVAL: Duration = Duration::from_secs(1);

/// Bytes of a segment end in the vertex buffer.
const VERTEX_SIZE: BufferAddress = size_of::<LineVertex>() as BufferAddress;

/// The line pipeline and the GPU buffer the segments are copied into each frame.
pub(crate) struct LinePass {
    pipeline: RenderPipeline,
    vertices: wgpu::Buffer,
    /// Segment ends `vertices` can hold.
    capacity: usize,
    /// Segment ends copied for the frame.
    vertex_count: u32,
}

impl LinePass {
    /// The pass drawing into images of `format`, reading the camera from `view`.
    pub(crate) fn new(device: &Device, format: TextureFormat, view: &ViewUniform) -> Self {
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("render.debug_lines"),
            source: ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("render.debug_lines"),
            bind_group_layouts: &[Some(view.layout())],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("render.debug_lines"),
            layout: Some(&layout),
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vertex_main"),
                compilation_options: PipelineCompilationOptions::default(),
                buffers: &[Some(VertexBufferLayout {
                    array_stride: VERTEX_SIZE,
                    step_mode: VertexStepMode::Vertex,
                    attributes: &vertex_attr_array![0 => Float32x3, 1 => Float32x3],
                })],
            },
            primitive: PrimitiveState {
                topology: PrimitiveTopology::LineList,
                ..PrimitiveState::default()
            },
            depth_stencil: None,
            multisample: MultisampleState::default(),
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("fragment_main"),
                compilation_options: PipelineCompilationOptions::default(),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            pipeline,
            vertices: create_vertex_buffer(device, INITIAL_VERTEX_CAPACITY),
            capacity: INITIAL_VERTEX_CAPACITY,
            vertex_count: 0,
        }
    }

    /// Copies the frame's segment ends to the GPU, growing the buffer if they do not fit. Beyond the largest
    /// buffer the GPU accepts, the last segments are left out, with a warning.
    pub(crate) fn prepare(&mut self, device: &Device, queue: &Queue, vertices: &[LineVertex]) {
        let max_vertices = max_vertices(device);
        let vertices = if vertices.len() > max_vertices {
            log_every!(
                OVERFLOW_REPORT_INTERVAL,
                Level::Warn,
                "{} debug line segments, only the first {} drawn: the GPU takes no more",
                vertices.len() / 2,
                max_vertices / 2
            );
            &vertices[..max_vertices]
        } else {
            vertices
        };
        if vertices.len() > self.capacity {
            self.capacity = vertices.len().next_power_of_two().min(max_vertices);
            debug!("debug lines buffer grown to {} segment ends", self.capacity);
            self.vertices = create_vertex_buffer(device, self.capacity);
        }
        self.vertex_count = u32::try_from(vertices.len()).expect("capped by `max_vertices`");
        profile_set!("render.debug_lines", u64::from(self.vertex_count / 2));
        if !vertices.is_empty() {
            queue.write_buffer(&self.vertices, 0, bytemuck::cast_slice(vertices));
        }
    }

    /// Draws the segments [`prepare`](Self::prepare)d for the frame into `pass`.
    pub(crate) fn draw(&self, pass: &mut RenderPass<'_>, view: &ViewUniform) {
        if self.vertex_count == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, view.bind_group(), &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.draw(0..self.vertex_count, 0..1);
    }
}

/// The most segment ends a vertex buffer of `device` holds, an even number (whole segments) that a draw can
/// count.
fn max_vertices(device: &Device) -> usize {
    let max = (device.limits().max_buffer_size / VERTEX_SIZE).min(u64::from(u32::MAX));
    usize::try_from(max).unwrap_or(usize::MAX) & !1
}

/// A vertex buffer for `capacity` segment ends.
fn create_vertex_buffer(device: &Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&BufferDescriptor {
        label: Some("render.debug_lines"),
        size: capacity as BufferAddress * VERTEX_SIZE,
        usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

#[cfg(test)]
mod tests {
    use wgpu::naga::front::wgsl;
    use wgpu::naga::valid::{Capabilities, ValidationFlags, Validator};

    use super::*;

    #[test]
    fn shader_compiles() {
        let module = wgsl::parse_str(SHADER).expect("the shader parses");
        Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .expect("the shader is valid");
    }

    #[test]
    fn vertex_layout_matches_the_shader() {
        // Two `vec3<f32>`, tightly packed.
        assert_eq!(VERTEX_SIZE, 24);
    }
}
