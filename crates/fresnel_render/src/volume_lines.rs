//! The lines of the volumes debug view ([`DebugView::Volumes`](crate::DebugView)), in development builds: each
//! volume's shape, and its blend margin fainter around it.

use fresnel_app::{FrameTime, Position};
use fresnel_core::math::Vec3;
use fresnel_ecs::{Query, Res, ResMut, Resource};
use fresnel_volumes::{Volume, VolumeShape, heading_axes};

use crate::camera::{Camera, CameraAxes};
use crate::color::Color;
use crate::debug_lines::DebugLines;

/// The color of a volume's shape, linear: a cyan seen against most scenes.
const SHAPE_COLOR: Color = Color::new(0.1, 0.85, 1.0);
/// The color of a volume's margin, linear: the shape's, fainter.
const MARGIN_COLOR: Color = Color::new(0.02, 0.25, 0.32);

/// The volumes' lines of the frame, a resource the presentation fills in development builds, which the renderer
/// draws over the frame while the volumes debug view shows.
#[derive(Default)]
pub(crate) struct VolumeLines(pub(crate) DebugLines);

impl Resource for VolumeLines {}

/// Draws each placed volume at its interpolated position: its shape, then, if it has a margin, the shape grown by
/// it (a box's corners lie a little beyond its margin's true, rounded outline). Spheres face the camera.
pub(crate) fn draw_volumes(
    volumes: Query<(&Volume, &Position)>,
    camera: Res<Camera>,
    time: Res<FrameTime>,
    mut lines: ResMut<VolumeLines>,
) {
    let lines = &mut lines.0;
    lines.clear();
    let axes = camera.angle.axes();
    for (volume, position) in volumes.iter() {
        let center = position.interpolated(time.interpolation());
        push_shape(lines, volume.shape, (center, 0.0), axes, SHAPE_COLOR);
        if volume.margin_m > 0.0 {
            push_shape(
                lines,
                volume.shape,
                (center, volume.margin_m),
                axes,
                MARGIN_COLOR,
            );
        }
    }
}

/// Adds `shape`'s outline at `center`, grown by `grown_m` meters on every side, seen through `axes`.
fn push_shape(
    lines: &mut DebugLines,
    shape: VolumeShape,
    (center, grown_m): (Vec3, f32),
    axes: CameraAxes,
    color: Color,
) {
    let ground = [Vec3::X, Vec3::Y];
    match shape {
        VolumeShape::Box { size_m, heading } => {
            push_box(
                lines,
                center,
                heading_axes(heading),
                size_m * 0.5 + grown_m,
                color,
            );
        }
        VolumeShape::Cylinder { radius_m, height_m } => {
            let radius_m = radius_m + grown_m;
            let half_height = Vec3::Z * (height_m * 0.5 + grown_m);
            lines.push_circle(center - half_height, ground, radius_m, color);
            lines.push_circle(center + half_height, ground, radius_m, color);
            for side in [Vec3::X, Vec3::Y, Vec3::NEG_X, Vec3::NEG_Y] {
                let at = center + side * radius_m;
                lines.push(at - half_height, at + half_height, color);
            }
        }
        VolumeShape::Sphere { radius_m } => {
            let radius_m = radius_m + grown_m;
            lines.push_circle(center, [axes.right, axes.up], radius_m, color);
            lines.push_circle(center, ground, radius_m, color);
        }
        VolumeShape::Everywhere => {}
    }
}

/// Adds the twelve edges of the box at `center` whose own x and y axes are `axes`, `half_size` meters from its
/// center along each.
fn push_box(
    lines: &mut DebugLines,
    center: Vec3,
    [right, forward]: [Vec3; 2],
    half_size: Vec3,
    color: Color,
) {
    // Corner `index`'s bits say on which side of each axis it lies.
    let corner = |index: u8| {
        let side = |bit: u8| if index & bit == 0 { -1.0 } else { 1.0 };
        center
            + right * side(1) * half_size.x
            + forward * side(2) * half_size.y
            + Vec3::Z * side(4) * half_size.z
    };
    for index in 0..8 {
        for bit in [1, 2, 4] {
            if index & bit == 0 {
                lines.push(corner(index), corner(index | bit), color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::CameraAngle;

    fn outline(shape: VolumeShape, grown_m: f32) -> DebugLines {
        let mut lines = DebugLines::new();
        push_shape(
            &mut lines,
            shape,
            (Vec3::ZERO, grown_m),
            CameraAngle::DIMETRIC.axes(),
            SHAPE_COLOR,
        );
        lines
    }

    #[test]
    fn a_box_is_drawn_by_its_twelve_edges_grown_by_its_margin() {
        let lines = outline(
            VolumeShape::Box {
                size_m: Vec3::new(4.0, 2.0, 2.0),
                heading: 0.0,
            },
            1.0,
        );
        let vertices = lines.vertices();
        assert_eq!(vertices.len(), 24);
        assert!(
            vertices
                .iter()
                .all(|vertex| vertex.position.abs() == Vec3::new(3.0, 2.0, 2.0))
        );
    }

    #[test]
    fn a_global_volume_has_no_outline() {
        assert!(outline(VolumeShape::Everywhere, 1.0).vertices().is_empty());
    }
}
