//! The camera as the GPU reads it: one uniform buffer, bound by every pass that draws the world.

use std::mem::size_of;
use std::num::NonZeroU64;

use fresnel_core::math::Mat4;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingType, Buffer, BufferBindingType, BufferDescriptor, BufferUsages,
    Device, Queue, ShaderStages,
};

/// Bytes of the view: the view-projection matrix.
const VIEW_SIZE: u64 = size_of::<Mat4>() as u64;

/// The frame's view-projection matrix in a GPU buffer, and how shaders bind it: group 0, binding 0.
pub(crate) struct ViewUniform {
    buffer: Buffer,
    layout: BindGroupLayout,
    bind_group: BindGroup,
}

impl ViewUniform {
    pub(crate) fn new(device: &Device) -> Self {
        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("render.view"),
            size: VIEW_SIZE,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("render.view"),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(VIEW_SIZE),
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("render.view"),
            layout: &layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        Self {
            buffer,
            layout,
            bind_group,
        }
    }

    /// Sets the frame's view-projection matrix, for the passes submitted after this call.
    pub(crate) fn write(&self, queue: &Queue, view_projection: Mat4) {
        queue.write_buffer(&self.buffer, 0, bytemuck::bytes_of(&view_projection));
    }

    /// How pipelines declare the view: their group 0.
    pub(crate) fn layout(&self) -> &BindGroupLayout {
        &self.layout
    }

    pub(crate) fn bind_group(&self) -> &BindGroup {
        &self.bind_group
    }
}
