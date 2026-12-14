//! The markers of the shadows debug view ([`DebugView::Shadows`](crate::output_pass::DebugView)): a circle
//! around each point, spot and area light casting shadows this frame, in the color its slot's shadows show in.

use crate::camera::CameraAxes;
use crate::debug_lines::DebugLines;
use crate::output_pass::SHADOW_SLOT_COLORS;
use crate::shadow_slots::{ShadowLight, ShadowSlots};

/// Meters from a marked light to its circle.
const MARKER_RADIUS_M: f32 = 0.4;

/// Adds to `lines` a circle around each light at a point holding a slot of `slots`, facing the camera of `axes`.
pub(crate) fn mark_shadow_casters(lines: &mut DebugLines, slots: &ShadowSlots, axes: CameraAxes) {
    for (slot, held) in slots.slots().iter().enumerate() {
        let Some(ShadowLight::Point { position, .. }) = held.map(|held| held.light) else {
            continue;
        };
        lines.push_circle(
            position,
            [axes.right, axes.up],
            MARKER_RADIUS_M,
            SHADOW_SLOT_COLORS[slot % SHADOW_SLOT_COLORS.len()],
        );
    }
}
