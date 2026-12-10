//! The orthographic camera: what part of the world the window shows, and from which angle.

mod angle;
mod view;

use fresnel_assets::ProjectSettings;
use fresnel_core::math::camera::rh::proj::directx::orthographic;
use fresnel_core::math::camera::rh::view::look_to_mat4;
use fresnel_core::math::{UVec2, Vec2, Vec3};
use fresnel_ecs::Resource;

pub use angle::CameraAngle;
pub(crate) use angle::CameraAxes;
pub use view::CameraView;

/// Width over height of the area a game is designed for, which is always fully visible (see
/// [`Camera::view_height`]).
const REFERENCE_ASPECT: f32 = 16.0 / 9.0;

/// Distance from the target back to the camera's eye, in meters: what lies up to this far in front of or behind
/// the target, along the view, is drawn.
const EYE_DISTANCE: f32 = 1000.0;

/// Height of the view in meters when nothing sets it: about ten character heights.
const DEFAULT_VIEW_HEIGHT: f32 = 20.0;

/// The orthographic camera the window shows the world through, a resource the presentation may change.
///
/// Without the resource in the world, the renderer uses [`Camera::default`]. Editor viewports can make their own
/// cameras: [`view`](Self::view) depends on nothing else.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// The point of the world at the center of the window, in meters.
    pub target: Vec3,
    /// The angle the world is seen from: the project's ([`Camera::for_project`]).
    pub angle: CameraAngle,
    /// The zoom: meters of the world the window's height shows, measured across the view (not along the ground),
    /// for a 16:9 window; smaller zooms in. The same amount of world shows at every resolution, and whatever the
    /// window's shape, the 16:9 area this gives is always fully visible: wider windows (21:9) show more on the
    /// sides, narrower ones (16:10, 4:3) more above and below.
    pub view_height: f32,
}

impl Resource for Camera {}

impl Default for Camera {
    /// Looking at the origin, at the default project's angle (2:1 dimetric), about ten character heights high.
    fn default() -> Self {
        Self::for_project(&ProjectSettings::default())
    }
}

impl Camera {
    /// Looking at the origin, at the angle of the game's `project` settings, about ten character heights high:
    /// the angle its sprites were rendered at.
    #[must_use]
    pub fn for_project(project: &ProjectSettings) -> Self {
        Self {
            target: Vec3::ZERO,
            angle: CameraAngle {
                elevation: project.camera_elevation,
                yaw: project.camera_yaw,
            },
            view_height: DEFAULT_VIEW_HEIGHT,
        }
    }

    /// The camera as seen through a viewport (a window, an editor panel) of `viewport` physical pixels: its
    /// matrices, and the conversions between the viewport's pixels and the world. A side of zero pixels (a
    /// minimized window) counts as one.
    ///
    /// The target shows exactly at the viewport's center, between pixels if need be: the camera moves smoothly
    /// at any speed.
    #[must_use]
    pub fn view(&self, viewport: UVec2) -> CameraView {
        let viewport = viewport.max(UVec2::ONE).as_vec2();
        let half_size = self.visible_size(viewport.x / viewport.y) / 2.0;
        let axes = self.angle.axes();
        let eye = self.target - axes.forward * EYE_DISTANCE;
        let view = look_to_mat4(eye, axes.forward, axes.up);
        // wgpu's clip space is DirectX's: depth from 0 to 1, y up.
        let projection = orthographic(
            -half_size.x,
            half_size.x,
            -half_size.y,
            half_size.y,
            0.0,
            2.0 * EYE_DISTANCE,
        );
        CameraView::new(projection * view, viewport, axes)
    }

    /// Meters of the world across and up the view, for a viewport `aspect` times wider than high: the reference
    /// area fits in it.
    fn visible_size(&self, aspect: f32) -> Vec2 {
        if aspect >= REFERENCE_ASPECT {
            Vec2::new(self.view_height * aspect, self.view_height)
        } else {
            let width = self.view_height * REFERENCE_ASPECT;
            Vec2::new(width, width / aspect)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::*;

    /// Largest rounding error accepted on angles converted from the project's degrees, in radians.
    const TOLERANCE: f32 = 1e-6;

    fn assert_angle_near(actual: CameraAngle, expected: CameraAngle) {
        assert!(
            (actual.elevation - expected.elevation).abs() < TOLERANCE
                && (actual.yaw - expected.yaw).abs() < TOLERANCE,
            "{actual:?} is not {expected:?}"
        );
    }

    #[test]
    fn the_default_camera_is_dimetric_like_the_default_project() {
        assert_angle_near(Camera::default().angle, CameraAngle::DIMETRIC);
    }

    #[test]
    fn a_project_camera_looks_at_the_origin_from_the_project_angle() {
        let project = ProjectSettings {
            camera_elevation: FRAC_PI_2,
            camera_yaw: 0.0,
            ..ProjectSettings::default()
        };
        let camera = Camera::for_project(&project);
        assert_eq!(camera.angle, CameraAngle::TOP_DOWN);
        assert_eq!(camera.target, Vec3::ZERO);
        assert_eq!(camera.view_height, DEFAULT_VIEW_HEIGHT);
    }
}
