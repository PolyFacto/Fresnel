//! The camera as the GPU reads it: one uniform buffer, bound by every pass that draws the world.

use std::mem::size_of;
use std::num::NonZeroU64;

use bytemuck::{Pod, Zeroable};
use fresnel_core::math::{Mat4, Vec4};
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingType, Buffer, BufferBindingType, BufferDescriptor, BufferUsages,
    Device, Queue, ShaderStages,
};

use crate::camera::CameraView;

/// The source of a shader that reads the view, a path relative to `src/`: the declaration of the view
/// (`shaders/view.wgsl`: `View`, group 0, binding 0), followed by the shader.
macro_rules! with_view {
    ($shader:literal) => {
        concat!(include_str!("shaders/view.wgsl"), include_str!($shader))
    };
}
pub(crate) use with_view;

/// The view as the shaders read it (`View` in `shaders/view.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct GpuView {
    /// World to clip space.
    view_projection: Mat4,
    /// Right on the screen, in the world; `w` is unused.
    right: Vec4,
    /// Up the screen, in the world; `w` is unused.
    up: Vec4,
}

/// Bytes of the view in the buffer.
const VIEW_SIZE: u64 = size_of::<GpuView>() as u64;

/// The frame's camera in a GPU buffer, and how shaders bind it: group 0, binding 0.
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

    /// Sets the frame's camera, for the passes submitted after this call.
    pub(crate) fn write(&self, queue: &Queue, view: &CameraView) {
        let axes = view.axes();
        let view = GpuView {
            view_projection: view.view_projection(),
            right: axes.right.extend(0.0),
            up: axes.up.extend(0.0),
        };
        queue.write_buffer(&self.buffer, 0, bytemuck::bytes_of(&view));
    }

    /// How pipelines declare the view: their group 0.
    pub(crate) fn layout(&self) -> &BindGroupLayout {
        &self.layout
    }

    pub(crate) fn bind_group(&self) -> &BindGroup {
        &self.bind_group
    }
}

/// Checks that `source` is valid WGSL, as naga sees it: a broken shader fails CI, which has no GPU.
///
/// # Panics
///
/// If it is not.
#[cfg(test)]
pub(crate) fn assert_shader_is_valid(source: &str) {
    use wgpu::naga::front::wgsl;
    use wgpu::naga::valid::{Capabilities, ValidationFlags, Validator};

    let module = wgsl::parse_str(source).expect("the shader parses");
    Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&module)
        .expect("the shader is valid");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_layout_matches_the_shader() {
        // A 4×4 matrix, then two `vec4<f32>`, tightly packed.
        assert_eq!(VIEW_SIZE, 96);
    }
}
