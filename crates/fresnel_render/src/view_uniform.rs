//! The camera as the GPU reads it: one uniform buffer, bound by every pass that draws the world or reads it back. The profiling
//! overlay binds another, which draws in the window's pixels.

use std::mem::size_of;
use std::num::NonZeroU64;

use bytemuck::{Pod, Zeroable};
#[cfg(feature = "profiling")]
use fresnel_core::math::UVec2;
#[cfg(feature = "profiling")]
use fresnel_core::math::camera::rh::proj::directx::orthographic;
use fresnel_core::math::{Mat4, Vec2, Vec4};
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingType, Buffer, BufferBindingType, BufferDescriptor, BufferUsages,
    Device, Queue, ShaderStages,
};

use crate::camera::CameraView;
use crate::mipmap_bias::MipmapBias;

/// The source of a shader that reads the view, from files given by paths relative to `src/`: the declaration of
/// the view (`shaders/view.wgsl`: `View`, group 0, binding 0), followed by the files, in order (shared functions
/// first, then the shader).
macro_rules! with_view {
    ($($shader:literal),+) => {
        concat!(include_str!("shaders/view.wgsl"), $(include_str!($shader)),+)
    };
}
pub(crate) use with_view;

/// Where the frame's view stands in time, for the temporal anti-aliasing: how far it moves the camera within a
/// pixel, and the camera of the previous frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TemporalView {
    /// What the frame moves the clip space by, within a pixel: zero without the temporal anti-aliasing.
    pub(crate) jitter: Vec2,
    /// World to clip space at the previous frame, not moved within a pixel.
    pub(crate) previous_view_projection: Mat4,
}

/// The view as the shaders read it (`View` in `shaders/view.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct GpuView {
    /// World to clip space, moved by the jitter.
    view_projection: Mat4,
    /// Clip space to world, the jitter included: what rebuilds a pixel's position from its depth.
    inverse_view_projection: Mat4,
    /// World to clip space at the previous frame, without its jitter.
    previous_view_projection: Mat4,
    /// Right on the screen, in the world; `w` is unused.
    right: Vec4,
    /// Up the screen, in the world; `w` is unused.
    up: Vec4,
    /// Into the screen, in the world; `w` is the clip space's depth per meter along it.
    forward: Vec4,
    /// `x` is the bias of the mipmap level packed sprites are read at; `yzw` are unused.
    sprite_sampling: Vec4,
    /// `xy` is what the jitter moves the clip space by; `zw` are unused.
    jitter: Vec4,
}

impl GpuView {
    /// The view of `camera` at `temporal`: the world through it, moved by the jitter, packed sprites read with
    /// `mipmap_bias`.
    pub(crate) fn of_camera(
        camera: &CameraView,
        mipmap_bias: MipmapBias,
        temporal: &TemporalView,
    ) -> Self {
        let axes = camera.axes();
        let jitter = temporal.jitter.extend(0.0);
        Self {
            view_projection: Mat4::from_translation(jitter) * camera.view_projection(),
            inverse_view_projection: camera.inverse_view_projection()
                * Mat4::from_translation(-jitter),
            previous_view_projection: temporal.previous_view_projection,
            right: axes.right.extend(0.0),
            up: axes.up.extend(0.0),
            forward: axes.forward.extend(camera.clip_depth_per_meter()),
            sprite_sampling: Vec4::new(mipmap_bias.0, 0.0, 0.0, 0.0),
            jitter: temporal.jitter.extend(0.0).extend(0.0),
        }
    }

    /// The view of a viewport of `viewport` physical pixels, flat on the screen: positions are pixels from its
    /// top-left corner, y going down, so up the screen is −y. What the profiling overlay draws through.
    #[cfg(feature = "profiling")]
    pub(crate) fn screen(viewport: UVec2) -> Self {
        let size = viewport.max(UVec2::ONE).as_vec2();
        // Everything is drawn at depth 0, between the near and far planes.
        let view_projection = orthographic(0.0, size.x, size.y, 0.0, -1.0, 1.0);
        Self {
            view_projection,
            inverse_view_projection: view_projection.inverse(),
            // Still on the screen.
            previous_view_projection: view_projection,
            right: Vec4::X,
            up: Vec4::NEG_Y,
            // Nothing drawn through it has depth.
            forward: Vec4::Z,
            // Nor packed sprites.
            sprite_sampling: Vec4::ZERO,
            jitter: Vec4::ZERO,
        }
    }
}

/// Bytes of the view in the buffer.
const VIEW_SIZE: u64 = size_of::<GpuView>() as u64;

/// The frame's view in a GPU buffer, and how shaders bind it: group 0, binding 0.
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
                visibility: ShaderStages::VERTEX_FRAGMENT | ShaderStages::COMPUTE,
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

    /// Sets the frame's view, for the passes submitted after this call.
    pub(crate) fn write(&self, queue: &Queue, view: &GpuView) {
        queue.write_buffer(&self.buffer, 0, bytemuck::bytes_of(view));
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
    #[cfg(feature = "profiling")]
    use fresnel_core::math::Vec3;

    use super::*;

    #[test]
    fn view_layout_matches_the_shader() {
        // Three 4×4 matrices, then five `vec4<f32>`, tightly packed.
        assert_eq!(VIEW_SIZE, 272);
    }

    #[cfg(feature = "profiling")]
    #[test]
    fn the_screen_view_maps_pixels_from_the_top_left_corner() {
        let view = GpuView::screen(UVec2::new(1280, 800));
        let clip = |x: f32, y: f32| view.view_projection.project_point3(Vec3::new(x, y, 0.0));
        let top_left = clip(0.0, 0.0);
        let bottom_right = clip(1280.0, 800.0);
        let center = clip(640.0, 400.0);
        assert!((top_left - Vec3::new(-1.0, 1.0, top_left.z)).length() < 1e-6);
        assert!((bottom_right - Vec3::new(1.0, -1.0, bottom_right.z)).length() < 1e-6);
        assert!(center.truncate().length() < 1e-6);
        assert!((0.0..=1.0).contains(&center.z));
        // A quad drawn upwards from a pixel goes towards the top of the window.
        assert!(clip(0.0, 400.0 + view.up.y).y > center.y);
    }
}
