//! The origin of the prefab open: the point it is placed at (ADR 0069), the world's origin while it is edited. Marked
//! by a short arm along each axis of the world, in the gizmos' colors, around a dot; drawn over the picture, never
//! hidden, keeping its size on the screen whatever the zoom.

use egui::{Color32, Painter, Stroke};
use fresnel_core::math::Vec3;

use super::gizmos::{AXES, AXIS_COLORS, Sight};

/// Length of each arm on the screen, in points.
const ARM_LENGTH: f32 = 28.0;
/// Width of an arm, in points.
const ARM_WIDTH: f32 = 2.0;
/// Radius of the dot at the origin, in points.
const DOT_RADIUS: f32 = 4.0;
/// What outlines the arms and the dot, so that they read over light and dark sprites alike.
const OUTLINE: Color32 = Color32::from_black_alpha(160);
/// How much wider than what it outlines the outline is, in points.
const OUTLINE_WIDTH: f32 = 2.0;

/// Paints the origin with `painter`, in the view of `sight`.
pub(super) fn paint(painter: &Painter, sight: &Sight<'_>) {
    let origin = sight.to_screen(Vec3::ZERO);
    let arms = AXES.map(|axis| {
        let way = (sight.to_screen(axis) - origin).normalized();
        [origin, origin + way * ARM_LENGTH]
    });
    for arm in arms {
        painter.line_segment(arm, Stroke::new(ARM_WIDTH + OUTLINE_WIDTH, OUTLINE));
    }
    for (arm, color) in arms.into_iter().zip(AXIS_COLORS) {
        painter.line_segment(arm, Stroke::new(ARM_WIDTH, color));
    }
    painter.circle(
        origin,
        DOT_RADIUS,
        Color32::WHITE,
        Stroke::new(OUTLINE_WIDTH / 2.0, OUTLINE),
    );
}
