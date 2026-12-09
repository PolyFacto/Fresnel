//! The angle the camera looks at the world from.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, FRAC_PI_6};

use fresnel_core::math::{Vec2, Vec3};

/// Elevation of true isometry, in radians: `atan(1/√2)`, about 35.26°, the angle at which the world's three axes
/// look equally long on screen.
const TRUE_ISOMETRIC_ELEVATION: f32 = 0.615_479_7;

/// The angle the camera looks at the world from: a per-project setting (`docs/architecture/rendering.md`),
/// which the sprites are rendered at.
///
/// The constants are the usual choices. Lower elevations show more of characters and walls, higher ones more of
/// the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraAngle {
    /// How far the camera looks down, in radians: 0 looks along the ground (side view), π/2 straight down
    /// (top-down view).
    pub elevation: f32,
    /// Where the camera faces, in radians, like a compass heading seen from above: 0 faces +Y, π/2 faces +X.
    pub yaw: f32,
}

impl CameraAngle {
    /// 2:1 dimetric, the classic "game isometric": 30° down, facing +X+Y. A square of ground looks twice as wide
    /// as it is high.
    pub const DIMETRIC: Self = Self {
        elevation: FRAC_PI_6,
        yaw: FRAC_PI_4,
    };

    /// True isometric: about 35.26° down, facing +X+Y. The world's three axes look equally long.
    pub const ISOMETRIC: Self = Self {
        elevation: TRUE_ISOMETRIC_ELEVATION,
        yaw: FRAC_PI_4,
    };

    /// Straight down, +X to the right and +Y up the screen, like a map.
    pub const TOP_DOWN: Self = Self {
        elevation: FRAC_PI_2,
        yaw: 0.0,
    };

    /// Along the ground, facing +Y: +X to the right and +Z up the screen. The ground is seen edge-on.
    pub const SIDE: Self = Self {
        elevation: 0.0,
        yaw: 0.0,
    };

    /// The direction of the ground (X and Y) that goes along `screen`, a direction of the screen (x right, y up),
    /// with the same length: what a stick or the arrow keys mean to a character walking on the ground. Up the
    /// screen is the way the camera faces, whatever its elevation.
    ///
    /// ```
    /// use fresnel_core::math::Vec2;
    /// use fresnel_render::CameraAngle;
    ///
    /// // Seen from above, up the screen is +Y.
    /// let up = CameraAngle::TOP_DOWN.ground_direction(Vec2::Y);
    /// assert!(up.abs_diff_eq(Vec2::Y, 1e-6));
    /// ```
    #[must_use]
    pub fn ground_direction(self, screen: Vec2) -> Vec2 {
        let (yaw_sin, yaw_cos) = self.yaw.sin_cos();
        let right = Vec2::new(yaw_cos, -yaw_sin);
        let up = Vec2::new(yaw_sin, yaw_cos);
        right * screen.x + up * screen.y
    }

    /// The directions of the screen in the world, for this angle.
    pub(crate) fn axes(self) -> CameraAxes {
        let (yaw_sin, yaw_cos) = self.yaw.sin_cos();
        let (elevation_sin, elevation_cos) = self.elevation.sin_cos();
        let forward = Vec3::new(
            yaw_sin * elevation_cos,
            yaw_cos * elevation_cos,
            -elevation_sin,
        );
        // Horizontal whatever the elevation: the screen's horizon stays level.
        let right = Vec3::new(yaw_cos, -yaw_sin, 0.0);
        CameraAxes {
            forward,
            right,
            up: right.cross(forward),
        }
    }
}

/// The directions of the screen in the world, of unit length and square to each other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CameraAxes {
    /// Into the screen: where the camera looks.
    pub(crate) forward: Vec3,
    /// Right on the screen.
    pub(crate) right: Vec3,
    /// Up the screen.
    pub(crate) up: Vec3,
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_1_SQRT_2;

    use super::*;

    /// Largest rounding error accepted on unit directions.
    const TOLERANCE: f32 = 1e-6;

    #[test]
    fn true_isometric_elevation_is_atan_of_one_over_root_two() {
        assert!((TRUE_ISOMETRIC_ELEVATION - FRAC_1_SQRT_2.atan()).abs() < TOLERANCE);
    }

    #[test]
    fn axes_are_unit_and_square() {
        for angle in [
            CameraAngle::DIMETRIC,
            CameraAngle::ISOMETRIC,
            CameraAngle::TOP_DOWN,
            CameraAngle::SIDE,
        ] {
            let axes = angle.axes();
            assert!((axes.forward.length() - 1.0).abs() < TOLERANCE, "{angle:?}");
            assert!((axes.up.length() - 1.0).abs() < TOLERANCE, "{angle:?}");
            assert!((axes.right.length() - 1.0).abs() < TOLERANCE, "{angle:?}");
            assert!(axes.forward.dot(axes.up).abs() < TOLERANCE, "{angle:?}");
            assert!(axes.forward.dot(axes.right).abs() < TOLERANCE, "{angle:?}");
            assert!(axes.right.dot(axes.up).abs() < TOLERANCE, "{angle:?}");
        }
    }

    #[test]
    fn ground_directions_follow_the_screen_whatever_the_elevation() {
        for angle in [
            CameraAngle::DIMETRIC,
            CameraAngle::ISOMETRIC,
            CameraAngle::SIDE,
        ] {
            let axes = angle.axes();
            let right = angle.ground_direction(Vec2::X);
            assert!(
                right.extend(0.0).abs_diff_eq(axes.right, TOLERANCE),
                "{angle:?}"
            );
            // Up the screen: where the camera looks, along the ground.
            let up = angle.ground_direction(Vec2::new(0.0, 2.0));
            let forward = axes.forward.truncate().normalize() * 2.0;
            assert!(up.abs_diff_eq(forward, TOLERANCE), "{angle:?}");
        }
    }

    #[test]
    fn top_down_looks_down_with_y_up_the_screen() {
        let axes = CameraAngle::TOP_DOWN.axes();
        assert!(axes.forward.abs_diff_eq(-Vec3::Z, TOLERANCE));
        assert!(axes.up.abs_diff_eq(Vec3::Y, TOLERANCE));
    }

    #[test]
    fn side_looks_along_y_with_z_up_the_screen() {
        let axes = CameraAngle::SIDE.axes();
        assert!(axes.forward.abs_diff_eq(Vec3::Y, TOLERANCE));
        assert!(axes.up.abs_diff_eq(Vec3::Z, TOLERANCE));
    }
}
