//! The orthographic camera: what part of the world the window shows, and from which angle.

mod angle;
mod view;

use fresnel_core::math::camera::rh::proj::directx::orthographic;
use fresnel_core::math::camera::rh::view::look_to_mat4;
use fresnel_core::math::{Mat4, UVec2, Vec2, Vec3};
use fresnel_ecs::Resource;

pub use angle::CameraAngle;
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
    /// The angle the world is seen from: the project's.
    pub angle: CameraAngle,
    /// The zoom: meters of the world the window's height shows, measured across the view (not along the ground),
    /// for a 16:9 window; smaller zooms in. The same amount of world shows at every resolution, and whatever the
    /// window's shape, the 16:9 area this gives is always fully visible: wider windows (21:9) show more on the
    /// sides, narrower ones (16:10, 4:3) more above and below.
    pub view_height: f32,
    /// Whether the view moves by whole pixels: the world's origin then always shows on a corner of a pixel, so
    /// that what stands still in the world keeps the same pixels as the camera moves, but slow camera motion
    /// steps one pixel at a time. Off, the view follows the target smoothly.
    pub is_pixel_snapped: bool,
}

impl Resource for Camera {}

impl Default for Camera {
    /// Looking at the origin, 2:1 dimetric, about ten character heights high.
    fn default() -> Self {
        Self {
            target: Vec3::ZERO,
            angle: CameraAngle::DIMETRIC,
            view_height: DEFAULT_VIEW_HEIGHT,
            is_pixel_snapped: true,
        }
    }
}

impl Camera {
    /// The camera as seen through a viewport (a window, an editor panel) of `viewport` physical pixels: its
    /// matrices, and the conversions between the viewport's pixels and the world. A side of zero pixels (a
    /// minimized window) counts as one.
    ///
    /// With [`is_pixel_snapped`](Self::is_pixel_snapped), the view moves by whole pixels: the world's origin
    /// always shows on a corner of a pixel, wherever the target is.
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
        let view_projection = projection * view;
        let view_projection = if self.is_pixel_snapped {
            snap_to_pixels(view_projection, viewport)
        } else {
            view_projection
        };
        CameraView::new(view_projection, viewport, axes)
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

/// `view_projection` moved by less than a pixel of `viewport`, so that the world's origin shows on a corner of a
/// pixel.
fn snap_to_pixels(view_projection: Mat4, viewport: Vec2) -> Mat4 {
    // Clip space spans two units across the viewport; pixel corners lie at whole pixels from its edge.
    let origin = (view_projection.project_point3(Vec3::ZERO).truncate() + 1.0) / 2.0 * viewport;
    let shift = (origin.round() - origin) * 2.0 / viewport;
    Mat4::from_translation(shift.extend(0.0)) * view_projection
}
