//! Draws the [`DebugLines`](crate::DebugLines) segments over the frame.

use std::mem::size_of;

use fresnel_core::profile_set;
use wgpu::{
    BufferAddress, BufferUsages, ColorTargetState, ColorWrites, Device, FragmentState,
    MultisampleState, PipelineCompilationOptions, PipelineLayoutDescriptor, PrimitiveState,
    PrimitiveTopology, Queue, RenderPass, RenderPipeline, RenderPipelineDescriptor,
    ShaderModuleDescriptor, ShaderSource, TextureFormat, VertexBufferLayout, VertexState,
    VertexStepMode, vertex_attr_array,
};

use crate::debug_lines::LineVertex;
use crate::frame_buffer::{BufferContents, FrameBuffer};
use crate::view_uniform::{ViewUniform, with_view};

/// The line shader: flat colored segments of the world.
const SHADER: &str = with_view!("shaders/debug_lines.wgsl");

/// The vertex buffer of the segments: it starts at a thousand segments, enough for a grid and a few gizmos.
const VERTICES: BufferContents = BufferContents {
    label: "render.debug_lines",
    items: "debug line segment ends",
    initial_capacity: 2048,
    group_len: 2,
    usage: BufferUsages::VERTEX,
};

/// Bytes of a segment end in the vertex buffer.
const VERTEX_SIZE: BufferAddress = size_of::<LineVertex>() as BufferAddress;

/// The line pipeline and the GPU buffer the segments are copied into each frame.
pub(crate) struct LinePass {
    pipeline: RenderPipeline,
    vertices: FrameBuffer<LineVertex>,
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
            vertices: FrameBuffer::new(device, VERTICES),
        }
    }

    /// Copies the frame's segment ends to the GPU. Beyond the largest buffer the GPU accepts, the last segments
    /// are left out, with a warning.
    pub(crate) fn prepare(&mut self, device: &Device, queue: &Queue, vertices: &[LineVertex]) {
        let vertex_count = self.vertices.write(device, queue, vertices);
        profile_set!("render.debug_lines", u64::from(vertex_count / 2));
    }

    /// Draws the segments [`prepare`](Self::prepare)d for the frame into `pass`; returns whether it drew any.
    pub(crate) fn draw(&self, pass: &mut RenderPass<'_>, view: &ViewUniform) -> bool {
        let vertex_count = self.vertices.len();
        if vertex_count == 0 {
            return false;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, view.bind_group(), &[]);
        pass.set_vertex_buffer(0, self.vertices.slice());
        pass.draw(0..vertex_count, 0..1);
        true
    }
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
    fn vertex_layout_matches_the_shader() {
        // Two `vec3<f32>`, tightly packed.
        assert_eq!(VERTEX_SIZE, 24);
    }
}
