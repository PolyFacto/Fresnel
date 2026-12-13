//! A value the CPU sets once a frame, in a uniform buffer of its own, and how shaders bind it: alone in its group,
//! at binding 0.

use std::marker::PhantomData;
use std::mem::size_of;
use std::num::NonZeroU64;

use bytemuck::Pod;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingType, Buffer, BufferBindingType, BufferDescriptor, BufferUsages,
    Device, Queue, ShaderStages,
};

/// A `T` in a uniform buffer, its group's layout and its bind group.
pub(crate) struct Uniform<T> {
    buffer: Buffer,
    layout: BindGroupLayout,
    bind_group: BindGroup,
    value: PhantomData<T>,
}

impl<T: Pod> Uniform<T> {
    /// The buffer named `label`, which the shaders of `visibility` read; zeroed until written.
    pub(crate) fn new(device: &Device, label: &str, visibility: ShaderStages) -> Self {
        let size = size_of::<T>() as u64;
        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some(label),
            size,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some(label),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(size),
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some(label),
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
            value: PhantomData,
        }
    }

    /// Sets the value, for the passes submitted after this call.
    pub(crate) fn write(&self, queue: &Queue, value: &T) {
        queue.write_buffer(&self.buffer, 0, bytemuck::bytes_of(value));
    }

    /// How pipelines declare the value's group.
    pub(crate) fn layout(&self) -> &BindGroupLayout {
        &self.layout
    }

    /// The value's group, to set where the pipeline declares it.
    pub(crate) fn bind_group(&self) -> &BindGroup {
        &self.bind_group
    }
}
