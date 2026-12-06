//! The materials of the sprites: how their normal maps and their ORM maps are encoded, and what
//! the sprites without them are drawn with.
//!
//! The encodings are repeated in `pbr.wgsl` and `sprite.wgsl`, which read the maps.

use std::f32::consts::FRAC_1_SQRT_2;

use fresnel_math::glam::Mat3;
use fresnel_math::{IsoProjection, Vec3, WorldPos};

use crate::Orientation;

/// The ORM texel of the sprites without an ORM map: no ambient occlusion, rough, and not
/// metallic, followed by an opaque alpha.
///
/// An ORM map holds, in its red, green and blue channels, as in glTF, the ambient occlusion, `0`
/// for a pixel the ambient light does not reach and `255` for one it fully reaches, the
/// roughness, from `0`, a mirror, to `255`, fully rough, and the metallic, from `0`, not
/// metallic, to `255`, a metal. Its values are linear, not sRGB. Its alpha says which texels
/// hold values: those of alpha `0` are filled from their neighbours (see `textures.rs`).
pub const DEFAULT_ORM: [u8; 4] = [u8::MAX, u8::MAX, 0, u8::MAX];

/// The texel of a normal map that encodes `normal`, a direction in the space of the camera,
/// followed by an opaque alpha.
///
/// A normal map holds the normal of each pixel of its image in the space of the camera, as the
/// normal maps of 2D games do: `x` goes to the right of the screen, `y` up the screen, and `z`
/// towards the camera. Each component, from `-1.0` to `1.0`, is stored from `0` to `255` in the
/// red, green and blue channels, linear and not sRGB: `(128, 128, 255)` is a pixel facing the
/// camera. Its alpha says which texels hold values: those of alpha `0` are filled from their
/// neighbours (see `textures.rs`). The normal read is normalised: `normal` need not be.
#[must_use]
pub fn normal_map_texel(normal: Vec3) -> [u8; 4] {
    let normal = normal.normalize_or(Vec3::Z);
    let [x, y, z] = normal.to_array().map(|component| {
        let unit = f32::midpoint(component, 1.0);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the value is clamped to the range of a byte first"
        )]
        let channel = (unit * f32::from(u8::MAX))
            .round()
            .clamp(0.0, f32::from(u8::MAX)) as u8;
        channel
    });
    [x, y, z, u8::MAX]
}

/// The direction up of the world, in the space of the camera.
///
/// The camera looks down on the ground at the angle whose sine is the height of a tile on the
/// screen divided by its width: a half for tiles twice as wide as high. Up the world is then up
/// the screen by its cosine, and towards the camera by its sine. A projection whose tiles are
/// higher than wide looks straight down.
pub(crate) fn world_up(projection: &IsoProjection) -> Vec3 {
    // One tile along `x` projects to half the width and half the height of a tile.
    let half_tile = projection.to_screen(WorldPos(Vec3::X)).0;
    let sine = (half_tile.y / half_tile.x).min(1.0);
    Vec3::new(0.0, (1.0 - sine * sine).sqrt(), sine)
}

/// Turns a direction of the world into the space of the camera, the space of the normal maps
/// (see [`normal_map_texel`]).
///
/// The diagonal of the ground that goes to the right of the screen goes along `x`, up the world
/// goes up and towards the camera, by the angle the camera looks down from, and the diagonal that
/// goes down the screen goes down and towards the camera, square to both. The camera looks down
/// on the ground at the angle whose sine is the height of a tile on the screen divided by its
/// width: up the world is `(0, 0.87, 0.5)` for tiles twice as wide as high. The matrix is a
/// rotation: it keeps lengths and angles. A tool that renders the normal map of a model turns the
/// normals of its surface with it before encoding them.
#[must_use]
pub fn world_to_camera(projection: &IsoProjection) -> Mat3 {
    let up = world_up(projection);
    let (cosine, sine) = (up.y, up.z);
    // The world axes `x` and `y` are half the diagonal to the right, plus and minus half the
    // diagonal down the screen.
    let right = Vec3::X * FRAC_1_SQRT_2;
    let down_the_screen = Vec3::new(0.0, -sine, cosine) * FRAC_1_SQRT_2;
    Mat3::from_cols(right + down_the_screen, down_the_screen - right, up)
}

/// The normal of the sprites of `orientation` without a normal map, in the space of the camera:
/// up the world for a flat sprite, and towards the camera for an upright one, as the planes of
/// their depths (see [`Orientation`]).
pub(crate) fn default_normal(projection: &IsoProjection, orientation: Orientation) -> Vec3 {
    match orientation {
        Orientation::Flat => world_up(projection),
        Orientation::Upright => Vec3::Z,
    }
}

#[cfg(test)]
mod tests {
    use fresnel_math::Vec2;

    use super::*;

    #[test]
    fn a_normal_facing_the_camera_is_the_usual_blue() {
        assert_eq!(normal_map_texel(Vec3::Z), [128, 128, 255, 255]);
        assert_eq!(normal_map_texel(Vec3::X), [255, 128, 128, 255]);
        assert_eq!(normal_map_texel(-Vec3::Y), [128, 0, 128, 255]);
        assert_eq!(
            normal_map_texel(Vec3::new(0.0, 0.0, 3.0)),
            [128, 128, 255, 255]
        );
    }

    #[test]
    fn tiles_twice_as_wide_as_high_are_seen_from_thirty_degrees() {
        let projection = IsoProjection::new(Vec2::new(128.0, 64.0), 64.0);
        let up = world_up(&projection);
        assert!((up - Vec3::new(0.0, 3.0_f32.sqrt() / 2.0, 0.5)).length() < 1e-6);
        assert_eq!(default_normal(&projection, Orientation::Flat), up);
        assert_eq!(default_normal(&projection, Orientation::Upright), Vec3::Z);
    }

    #[test]
    fn tiles_higher_than_wide_are_seen_from_above() {
        let projection = IsoProjection::new(Vec2::new(64.0, 128.0), 64.0);
        assert_eq!(world_up(&projection), Vec3::Z);
    }

    #[test]
    fn the_camera_space_is_turned_from_the_world_and_keeps_distances() {
        let projection = IsoProjection::new(Vec2::new(128.0, 64.0), 64.0);
        let to_camera = world_to_camera(&projection);
        for (axis, other) in [(Vec3::X, Vec3::Y), (Vec3::Y, Vec3::Z), (Vec3::Z, Vec3::X)] {
            assert!(((to_camera * axis).length() - 1.0).abs() < 1e-6);
            assert!((to_camera * axis).dot(to_camera * other).abs() < 1e-6);
        }
        assert!((to_camera * Vec3::Z - world_up(&projection)).length() < 1e-6);
        // The diagonal of the ground to the right of the screen goes along `x`.
        let right = to_camera * (Vec3::X - Vec3::Y).normalize();
        assert!((right - Vec3::X).length() < 1e-6);
        // Lower on the screen is down the screen, and towards the camera.
        let down = to_camera * (Vec3::X + Vec3::Y);
        assert!(down.y < 0.0 && down.z > 0.0, "{down}");
    }

    #[test]
    fn the_default_orm_is_rough_and_not_metallic() {
        assert_eq!(DEFAULT_ORM, [255, 255, 0, 255]);
    }
}
