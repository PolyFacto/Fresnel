//! The frame's grading as the output shader reads it (`Grading` in `shaders/grading.wgsl`): what the CPU computes
//! once a frame from the [`FramePostProcess`], so that each pixel does as little as it can.

use bytemuck::{Pod, Zeroable};
use fresnel_core::math::Vec3;

use super::FramePostProcess;
use super::white_balance::white_balance;
use crate::color::Color;

/// The strongest vignette: the corners keep a hundredth of their light. At 1, they would keep none, which no lens
/// does.
const MAX_VIGNETTE: f32 = 0.99;
/// The least gamma, as Blender's node takes it: its power, 1 / gamma, stays finite.
const MIN_GAMMA: f32 = 1e-6;

/// The grading of a frame (`Grading` in `shaders/grading.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct GpuGrading {
    /// The white balance's matrix, by columns, each padded to four components as WGSL lays out a `mat3x3`.
    white_balance: [[f32; 4]; 3],
    /// What multiplies a color's sRGB encoding, per channel, in the lift, gamma and gain: `(2 − lift) × gain`.
    balance_slope: [f32; 3],
    /// [`FramePostProcess::saturation`].
    saturation: f32,
    /// What is then added, per channel: `(lift − 1) × gain`.
    balance_offset: [f32; 3],
    /// How the vignette falls off: the square of the tangent of the angle a corner is seen at, from the lens'
    /// axis; 0 for none.
    vignette: f32,
    /// The power the decoded color is raised to, per channel: 1 / gamma.
    balance_power: [f32; 3],
    padding: f32,
}

impl GpuGrading {
    /// The grading `frame` gives.
    pub(crate) fn new(frame: &FramePostProcess) -> Self {
        let lift = Vec3::splat(frame.lift_base) + frame.lift_color.to_vec3();
        let gamma = scaled(frame.gamma_base, frame.gamma_color);
        let gain = scaled(frame.gain_base, frame.gain_color);
        let white_balance = white_balance(frame.temperature_k, frame.tint);
        Self {
            white_balance: [0, 1, 2].map(|column| white_balance.col(column).extend(0.0).to_array()),
            balance_slope: ((2.0 - lift) * gain).to_array(),
            saturation: frame.saturation,
            balance_offset: ((lift - 1.0) * gain).to_array(),
            vignette: vignette_spread(frame.vignette),
            balance_power: gamma.max(Vec3::splat(MIN_GAMMA)).recip().to_array(),
            padding: 0.0,
        }
    }
}

/// Blender's gamma and gain: the base value times the color.
fn scaled(base: f32, color: Color) -> Vec3 {
    base * color.to_vec3()
}

/// How a vignette of `strength` falls off: as through a lens whose image falls off as the fourth power of the
/// cosine of the angle from its axis, `1 / (1 + r² × spread)²` at `r` from the center (1 in the corners), the
/// spread setting how wide the lens sees so that the corners keep `1 − strength` of their light.
fn vignette_spread(strength: f32) -> f32 {
    let kept = 1.0 - strength.clamp(0.0, MAX_VIGNETTE);
    kept.sqrt().recip() - 1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The light the vignette keeps at `r` from the center, as `shaders/grading.wgsl` computes it.
    fn kept(spread: f32, r: f32) -> f32 {
        (1.0 + r * r * spread).powi(-2)
    }

    #[test]
    fn the_corners_keep_what_the_vignette_s_strength_leaves() {
        for strength in [0.0, 0.3, 0.8] {
            let spread = vignette_spread(strength);
            assert!((kept(spread, 1.0) - (1.0 - strength)).abs() < 1e-6);
            assert_eq!(kept(spread, 0.0), 1.0, "the center keeps it all");
        }
        assert!(vignette_spread(2.0).is_finite());
        assert_eq!(vignette_spread(-1.0), 0.0);
    }

    #[test]
    fn the_defaults_grade_nothing() {
        let grading = GpuGrading::new(&FramePostProcess::DEFAULT);
        assert_eq!(grading.balance_slope, [1.0; 3]);
        assert_eq!(grading.balance_offset, [0.0; 3]);
        assert_eq!(grading.balance_power, [1.0; 3]);
        assert_eq!(grading.saturation, 1.0);
        assert_eq!(grading.vignette, 0.0);
    }

    #[test]
    fn lift_gamma_and_gain_are_blender_s() {
        // Lift 0.1 + (1, 0.5, 1); gamma 2 × (1, 1, 0.5); gain 0.5 × (1, 2, 1).
        let grading = GpuGrading::new(&FramePostProcess {
            lift_base: 0.1,
            lift_color: Color::new(1.0, 0.5, 1.0),
            gamma_base: 2.0,
            gamma_color: Color::new(1.0, 1.0, 0.5),
            gain_base: 0.5,
            gain_color: Color::new(1.0, 2.0, 1.0),
            ..FramePostProcess::DEFAULT
        });
        let close = |ours: [f32; 3], expected: [f32; 3]| {
            Vec3::from(ours).abs_diff_eq(Vec3::from(expected), 1e-6)
        };
        // ((s − 1)(2 − lift) + 1) gain = s (2 − lift) gain + (lift − 1) gain.
        assert!(
            close(grading.balance_slope, [0.45, 1.4, 0.45]),
            "{grading:?}"
        );
        assert!(
            close(grading.balance_offset, [0.05, -0.4, 0.05]),
            "{grading:?}"
        );
        assert!(close(grading.balance_power, [0.5, 0.5, 1.0]), "{grading:?}");
    }
}
