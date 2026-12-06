//! The view: how the reference pixels around the camera map to the pixels of the target, and the
//! uniform buffer the shaders read it from.

use std::num::NonZero;

use bytemuck::{Pod, Zeroable};
use fresnel_math::{ScreenPos, Vec2};

/// A size in pixels, `(width, height)`, as a vector.
#[expect(
    clippy::cast_precision_loss,
    reason = "sizes of screens and images stay far below 2^24, which `f32` holds exactly"
)]
pub(crate) fn size_to_vec2((width, height): (u32, u32)) -> Vec2 {
    Vec2::new(width as f32, height as f32)
}

/// How many target pixels one reference pixel covers: the largest factor that fits the
/// reference resolution in the target. The other dimension of the target shows more of the
/// world.
pub(crate) fn scale_factor(target_size: (u32, u32), reference_size: (u32, u32)) -> f32 {
    let ratio = size_to_vec2(target_size) / size_to_vec2(reference_size);
    ratio.min_element()
}

/// The view of one frame, as the shaders of the sprites and of the lines read it from its
/// uniform buffer.
///
/// A screen position `s`, in reference pixels, is drawn at the target pixel
/// `s * scale + origin_px`. The top left corner of each sprite is rounded to a whole target
/// pixel, so that a sprite drawn at a scale of `1.0` covers whole pixels and is not blurred by
/// the filtering.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct View {
    /// The target pixel of the screen position `(0, 0)`.
    pub(crate) origin_px: [f32; 2],
    /// Clip space units per target pixel, `y` up in clip space and down on the target.
    pub(crate) clip_per_px: [f32; 2],
    /// Target pixels per reference pixel.
    pub(crate) scale: f32,
    /// Pads the structure to the size WGSL gives it, a multiple of the alignment of a `vec2`.
    padding: f32,
}

impl View {
    /// The view of a target of `target_size` pixels, for art made for `reference_size`, with
    /// the camera at the screen position `camera`.
    ///
    /// The camera is placed at the centre of the target, both rounded to whole target pixels, so
    /// that moving the camera never puts the sprites between two pixels.
    pub(crate) fn new(
        target_size: (u32, u32),
        reference_size: (u32, u32),
        camera: ScreenPos,
    ) -> Self {
        let scale = scale_factor(target_size, reference_size);
        let target = size_to_vec2(target_size);
        let centre_px = (target / 2.0).floor();
        let camera_px = (camera.0 * scale).round();
        Self {
            origin_px: (centre_px - camera_px).to_array(),
            clip_per_px: [2.0 / target.x, -2.0 / target.y],
            scale,
            padding: 0.0,
        }
    }
}

/// The uniform buffer of the [`View`] of each frame, which every pass of the frame reads, and the
/// bind group that gives it to their vertex shaders.
pub(crate) struct ViewUniform {
    layout: wgpu::BindGroupLayout,
    buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

impl ViewUniform {
    /// The uniform buffer of the view, empty until the first [`write`](Self::write).
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("view"),
            entries: &[Self::layout_entry(0)],
        });
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("view"),
            size: size_of::<View>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("view"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        Self {
            layout,
            buffer,
            bind_group,
        }
    }

    /// The entry of the uniform buffer of the view at `binding`, read by the vertex shaders, for
    /// the bind groups that give it with other resources.
    pub(crate) fn layout_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
        wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: NonZero::new(size_of::<View>() as u64),
            },
            count: None,
        }
    }

    /// The uniform buffer, for the bind groups that give it with other resources.
    pub(crate) fn buffer(&self) -> &wgpu::Buffer {
        &self.buffer
    }

    /// The layout of the bind group, for the pipelines that read the view.
    pub(crate) fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    /// The bind group that gives the view to the vertex shaders.
    pub(crate) fn bind_group(&self) -> &wgpu::BindGroup {
        &self.bind_group
    }

    /// Writes `view` to the buffer, for the passes recorded after it.
    pub(crate) fn write(&self, queue: &wgpu::Queue, view: &View) {
        queue.write_buffer(&self.buffer, 0, bytemuck::bytes_of(view));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REFERENCE: (u32, u32) = (1920, 1080);

    /// The target pixel of a screen position, as the shader computes it.
    fn to_target_px(view: &View, screen: Vec2) -> Vec2 {
        screen * view.scale + Vec2::from(view.origin_px)
    }

    /// The area of the world the target shows, in reference pixels.
    fn visible_size(target: (u32, u32)) -> Vec2 {
        size_to_vec2(target) / scale_factor(target, REFERENCE)
    }

    #[test]
    fn reference_resolution_scales_exactly_to_its_multiples() {
        assert_eq!(scale_factor((1920, 1080), REFERENCE), 1.0);
        assert_eq!(scale_factor((3840, 2160), REFERENCE), 2.0);
        assert_eq!(scale_factor((1280, 720), REFERENCE), 2.0 / 3.0);
        assert_eq!(scale_factor((2560, 1440), REFERENCE), 4.0 / 3.0);
    }

    #[test]
    fn other_aspect_ratios_show_more_of_the_world() {
        // The Steam Deck: the width fits, and the screen shows more of the world vertically.
        let deck = visible_size((1280, 800));
        assert!((deck - Vec2::new(1920.0, 1200.0)).abs().max_element() < 1e-3);
        // Ultrawide: the height fits, and the screen shows more of the world horizontally.
        assert_eq!(visible_size((2560, 1080)), Vec2::new(2560.0, 1080.0));
        // Never less than the reference resolution.
        for target in [
            (800, 600),
            (1024, 768),
            (1366, 768),
            (3440, 1440),
            (1080, 1920),
        ] {
            let visible = visible_size(target);
            assert!(
                visible.x >= 1920.0 - 1e-3 && visible.y >= 1080.0 - 1e-3,
                "{target:?}"
            );
        }
    }

    #[test]
    fn camera_is_drawn_at_the_centre_of_the_target() {
        let camera = Vec2::new(300.0, -120.0);
        let view = View::new((1280, 720), REFERENCE, ScreenPos(camera));
        assert_eq!(to_target_px(&view, camera), Vec2::new(640.0, 360.0));
    }

    #[test]
    fn camera_is_rounded_to_whole_target_pixels() {
        let view = View::new((1921, 1081), REFERENCE, ScreenPos::new(10.3, -4.6));
        assert_eq!(view.origin_px, [950.0, 545.0]);
        let origin = Vec2::from(view.origin_px);
        assert_eq!(origin, origin.round());
    }

    #[test]
    fn clip_space_covers_the_target() {
        let view = View::new((1280, 720), REFERENCE, ScreenPos::new(0.0, 0.0));
        let to_clip = |px: Vec2| px * Vec2::from(view.clip_per_px) + Vec2::new(-1.0, 1.0);
        assert_eq!(to_clip(Vec2::ZERO), Vec2::new(-1.0, 1.0));
        assert_eq!(to_clip(Vec2::new(1280.0, 720.0)), Vec2::new(1.0, -1.0));
    }

    #[test]
    fn view_matches_the_layout_of_the_shader() {
        assert_eq!(size_of::<View>(), 24);
    }
}
