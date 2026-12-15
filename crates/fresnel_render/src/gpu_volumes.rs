//! Volumes as the shaders read them (`shaders/volume_shape.wgsl`, ADR 0080): where each stands, and which of the
//! frame's volumes carrying something the GPU blends reach it (`gpu_fog.rs`, `gpu_ambient.rs`).

use bytemuck::{Pod, Zeroable};
use fresnel_core::math::{Vec3, Vec4};
use fresnel_volumes::{Volume, VolumeShape, heading_axes};

use crate::placed_volume::PlacedVolume;

/// Half of a whole: a box's half size, a cylinder's half height.
const HALF: f32 = 0.5;

/// A volume's shape as the shader reads it (`SHAPE_*` in `shaders/volume_shape.wgsl`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
enum GpuShape {
    Box = 0,
    Cylinder = 1,
    Sphere = 2,
    Everywhere = 3,
}

/// Where a volume stands, as the shader reads it (`VolumeShape` in `shaders/volume_shape.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct GpuVolumeShape {
    /// Where it stands, in meters.
    position: Vec3,
    /// A [`GpuShape`].
    shape: u32,
    /// A box's half size along its own axes; a cylinder's radius (`x`) and half height (`z`); a sphere's radius
    /// (`x`).
    pub(crate) extent: Vec3,
    margin_m: f32,
    /// A box's own x axis (`xy`) and y axis (`zw`) on the ground.
    pub(crate) axes: Vec4,
}

impl GpuVolumeShape {
    /// `volume` at `position` as the shader reads it; at the origin without a position (a global volume's, which
    /// needs none).
    pub(crate) fn new(volume: &Volume, position: Option<Vec3>) -> Self {
        let (shape, extent, axes) = match volume.shape {
            VolumeShape::Box { size_m, heading } => {
                let [right, forward] = heading_axes(heading);
                let axes = Vec4::new(right.x, right.y, forward.x, forward.y);
                (GpuShape::Box, size_m * HALF, axes)
            }
            VolumeShape::Cylinder { radius_m, height_m } => (
                GpuShape::Cylinder,
                Vec3::new(radius_m, radius_m, height_m * HALF),
                Vec4::ZERO,
            ),
            VolumeShape::Sphere { radius_m } => {
                (GpuShape::Sphere, Vec3::splat(radius_m), Vec4::ZERO)
            }
            VolumeShape::Everywhere => (GpuShape::Everywhere, Vec3::ZERO, Vec4::ZERO),
        };
        Self {
            position: position.unwrap_or(Vec3::ZERO),
            shape: shape as u32,
            extent,
            margin_m: volume.margin_m,
            axes,
        }
    }
}

/// The flags of `fields` that are named: each a field's `NAMES_*` flag, and whether its volume names it.
pub(crate) fn named_flags<const N: usize>(fields: [(bool, u32); N]) -> u32 {
    fields
        .into_iter()
        .filter(|(is_named, _)| *is_named)
        .fold(0, |named, (_, flag)| named | flag)
}

/// How many of the frame's volumes a camera may show, and how many of them the GPU was given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Gathered {
    /// The volumes the camera may show.
    pub(crate) in_view: usize,
    /// Those of them stored: as many as the slots hold.
    pub(crate) stored: u32,
}

/// Fills `slots` with those of `volumes`, in the order they apply, the camera may show (`may_show`), each as `to_gpu`
/// makes the shader read it: the last ones, of the highest priorities, when there are more than `slots`.
pub(crate) fn gather_in_view<T, G>(
    slots: &mut [G],
    volumes: &[PlacedVolume<T>],
    may_show: impl Fn(&PlacedVolume<T>) -> bool,
    to_gpu: impl Fn(&PlacedVolume<T>) -> G,
) -> Gathered {
    let shown = volumes.iter().filter(|placed| may_show(placed));
    let in_view = shown.clone().count();
    let kept = shown.skip(in_view.saturating_sub(slots.len()));
    let mut stored = 0;
    for (slot, placed) in slots.iter_mut().zip(kept) {
        *slot = to_gpu(placed);
        stored += 1;
    }
    Gathered { in_view, stored }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shape_s_layout_and_constants_are_the_shader_s() {
        // Three rows of 16 bytes: a multiple of 16, as the structures of uniform arrays need.
        assert_eq!(size_of::<GpuVolumeShape>(), 48);
        let shader = include_str!("shaders/volume_shape.wgsl");
        for (name, shape) in [
            ("BOX", GpuShape::Box),
            ("CYLINDER", GpuShape::Cylinder),
            ("SPHERE", GpuShape::Sphere),
            ("EVERYWHERE", GpuShape::Everywhere),
        ] {
            let constant = format!("const SHAPE_{name}: u32 = {}u;", shape as u32);
            assert!(shader.contains(&constant), "`{constant}` missing");
        }
    }

    #[test]
    fn a_shape_gives_its_half_sizes() {
        let cylinder = Volume {
            margin_m: 0.5,
            ..Volume::new(VolumeShape::Cylinder {
                radius_m: 2.0,
                height_m: 3.0,
            })
        };
        let shape = GpuVolumeShape::new(&cylinder, Some(Vec3::ONE));
        assert_eq!(shape.extent, Vec3::new(2.0, 2.0, 1.5));
        assert_eq!((shape.position, shape.margin_m), (Vec3::ONE, 0.5));
        assert_eq!(shape.shape, GpuShape::Cylinder as u32);
    }

    #[test]
    fn named_fields_set_their_flags() {
        assert_eq!(named_flags([(true, 1), (false, 2), (true, 8)]), 9);
        assert_eq!(named_flags([(false, 4)]), 0);
    }
}
