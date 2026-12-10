//! The markers of the shadows debug view ([`OutputView::Shadows`](crate::output_pass::OutputView)): a circle
//! around each point light casting shadows this frame, in the color its channel's shadows show in.

use std::f32::consts::TAU;

use crate::camera::CameraAxes;
use crate::debug_lines::DebugLines;
use crate::output_pass::SHADOW_CHANNEL_COLORS;
use crate::shadow_casters::{ShadowCasters, ShadowLight};

/// Meters from a marked light to its circle.
const MARKER_RADIUS_M: f32 = 0.4;
/// Segments of a marker's circle.
const MARKER_SEGMENTS: u32 = 24;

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
        let around = |segment: u32| {
            let angle = TAU * segment as f32 / MARKER_SEGMENTS as f32;
            position + (axes.right * angle.cos() + axes.up * angle.sin()) * MARKER_RADIUS_M
        };
        for segment in 0..MARKER_SEGMENTS {
            lines.push(
                around(segment),
                around(segment + 1),
                SHADOW_CHANNEL_COLORS[channel],
            );
        }
    }
}
