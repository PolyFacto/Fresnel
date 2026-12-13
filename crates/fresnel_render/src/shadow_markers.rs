//! The markers of the shadows debug view ([`DebugView::Shadows`](crate::output_pass::DebugView)): a circle
//! around each point light casting shadows this frame, in the color its channel's shadows show in.

use crate::camera::CameraAxes;
use crate::debug_lines::DebugLines;
use crate::output_pass::SHADOW_CHANNEL_COLORS;
use crate::shadow_casters::{ShadowCasters, ShadowLight};

/// Meters from a marked light to its circle.
const MARKER_RADIUS_M: f32 = 0.4;

/// Adds to `lines` a circle around each point light `casters` gave a channel, facing the camera of `axes`.
pub(crate) fn mark_shadow_casters(
    lines: &mut DebugLines,
    casters: &ShadowCasters,
    axes: CameraAxes,
) {
    for (channel, light) in casters.channels().iter().enumerate() {
        let Some(ShadowLight::Point { position, .. }) = light.map(|channel| channel.light) else {
            continue;
        };
        lines.push_circle(
            position,
            [axes.right, axes.up],
            MARKER_RADIUS_M,
            SHADOW_CHANNEL_COLORS[channel],
        );
    }
}
