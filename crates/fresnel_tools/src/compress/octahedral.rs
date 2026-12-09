//! Normals in two values, by the octahedral mapping (ADR 0041): the sphere of directions folded onto a square.
//!
//! The usual way to fit a normal in two channels, X and Y with Z recomputed as positive, fails here: the normals
//! of sprites are in the world's space, and a surface the camera sees from above may face slightly downward. The
//! octahedral mapping holds every direction, within 0.94° in two bytes. The lighting shader (M4) unfolds it with
//! [`decode`]'s formula.

use fresnel_core::math::{Vec2, Vec3};

/// The two values, from 0 to 1, holding the direction of `normal` (any length but 0).
pub(super) fn encode(normal: Vec3) -> Vec2 {
    let folded = normal.truncate() / normal.abs().element_sum();
    let square = if normal.z < 0.0 {
        let swapped = Vec2::new(folded.y, folded.x);
        (Vec2::ONE - swapped.abs()) * Vec2::new(sign(folded.x), sign(folded.y))
    } else {
        folded
    };
    square * 0.5 + Vec2::splat(0.5)
}

/// The unit normal whose direction `encode` gave as `values`.
pub(super) fn decode(values: Vec2) -> Vec3 {
    let square = values * 2.0 - Vec2::ONE;
    let mut normal = Vec3::new(square.x, square.y, 1.0 - square.abs().element_sum());
    let fold = (-normal.z).max(0.0);
    normal.x -= fold * sign(normal.x);
    normal.y -= fold * sign(normal.y);
    normal.normalize()
}

/// The sign of `value`, 0 counting as positive: the fold must send 0 somewhere.
fn sign(value: f32) -> f32 {
    if value >= 0.0 { 1.0 } else { -1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Largest angle between a normal and its decoding, in radians, before quantization: what 32-bit floats
    /// measure of an angle near 0.
    const EXACT_RAD: f32 = 1e-3;

    #[test]
    fn every_direction_comes_back() {
        let steps = 24;
        for latitude in 0..=steps {
            for longitude in 0..steps {
                let polar = std::f32::consts::PI * latitude as f32 / steps as f32;
                let azimuth = std::f32::consts::TAU * longitude as f32 / steps as f32;
                let normal = Vec3::new(
                    polar.sin() * azimuth.cos(),
                    polar.sin() * azimuth.sin(),
                    polar.cos(),
                );
                let values = encode(normal);
                assert!(values.cmpge(Vec2::ZERO).all() && values.cmple(Vec2::ONE).all());
                let angle = decode(values).angle_between(normal);
                assert!(angle < EXACT_RAD, "{normal}: {angle} rad");
            }
        }
    }

    #[test]
    fn up_is_the_center_and_down_the_corners() {
        assert_eq!(encode(Vec3::Z), Vec2::splat(0.5));
        assert_eq!(encode(Vec3::NEG_Z), Vec2::ONE);
    }
}
