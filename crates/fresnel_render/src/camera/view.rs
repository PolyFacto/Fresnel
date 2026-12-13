//! A camera seen through a viewport: its matrices, and the conversions between the viewport's pixels and the
//! world.

use fresnel_core::math::{Mat4, Ray, Vec2, Vec3};

use super::angle::CameraAxes;

/// A [`Camera`](super::Camera) seen through a viewport of a given size, from [`Camera::view`](super::Camera::view).
///
/// Screen positions are in the viewport's physical pixels, from its top-left corner, y going down: where the
/// window reports the cursor. Compute it once per frame and per viewport; it does not follow later changes of
/// the camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraView {
    /// World to clip space.
    view_projection: Mat4,
    /// Clip space to world.
    inverse: Mat4,
    /// Size of the viewport, in physical pixels.
    viewport: Vec2,
    /// The directions of the screen in the world.
    axes: CameraAxes,
}

impl CameraView {
    pub(super) fn new(view_projection: Mat4, viewport: Vec2, axes: CameraAxes) -> Self {
        Self {
            view_projection,
            inverse: view_projection.inverse(),
            viewport,
            axes,
        }
    }

    /// The directions of the screen in the world: what sprites face.
    pub(crate) fn axes(&self) -> CameraAxes {
        self.axes
    }

    /// The GPU's clip space depth of `point`: from 0, nearest, to 1.
    pub(crate) fn clip_depth(&self, point: Vec3) -> f32 {
        self.view_projection.project_point3(point).z
    }

    /// How much the GPU's clip space depth grows per meter along the view: what turns a sprite's depth offsets,
    /// in meters, into depth buffer values.
    pub(crate) fn clip_depth_per_meter(&self) -> f32 {
        self.clip_depth(self.axes.forward) - self.clip_depth(Vec3::ZERO)
    }

    /// Whether some of the sphere of `radius` meters around `center` may show: it touches the box the camera
    /// draws, grown by the radius (corners included, so a sphere just off a corner counts as showing).
    pub(crate) fn may_show_sphere(&self, center: Vec3, radius: f32) -> bool {
        let clip = self.view_projection.project_point3(center);
        // The orthographic projection is affine: a meter along any direction moves clip space by at most the
        // length of each row.
        let reach = Vec3::new(
            self.view_projection.row(0).truncate().length(),
            self.view_projection.row(1).truncate().length(),
            self.view_projection.row(2).truncate().length(),
        ) * radius;
        let (low, high) = (Vec3::new(-1.0, -1.0, 0.0) - reach, Vec3::ONE + reach);
        clip.cmpge(low).all() && clip.cmple(high).all()
    }

    /// Meters of the world the viewport shows across and up the screen.
    pub(crate) fn visible_size_m(&self) -> Vec2 {
        // The orthographic projection takes the visible width and height to the clip space's 2.
        2.0 / Vec2::new(
            self.view_projection.row(0).truncate().length(),
            self.view_projection.row(1).truncate().length(),
        )
    }

    /// The matrix taking world positions to the GPU's clip space (depth from 0, nearest, to 1).
    #[must_use]
    pub fn view_projection(&self) -> Mat4 {
        self.view_projection
    }

    /// The matrix taking the GPU's clip space back to world positions.
    pub(crate) fn inverse_view_projection(&self) -> Mat4 {
        self.inverse
    }

    /// Where `point` of the world shows in the viewport, in physical pixels. Points outside the view give
    /// positions outside the viewport.
    #[must_use]
    pub fn world_to_screen(&self, point: Vec3) -> Vec2 {
        let clip = self.view_projection.project_point3(point);
        (Vec2::new(clip.x, -clip.y) + 1.0) * 0.5 * self.viewport
    }

    /// The ray into the world under `pixel` of the viewport, from the nearest point the camera draws, going
    /// along the view.
    #[must_use]
    pub fn screen_ray(&self, pixel: Vec2) -> Ray {
        let clip = pixel / self.viewport * 2.0 - 1.0;
        let clip = Vec2::new(clip.x, -clip.y);
        let near = self.inverse.project_point3(clip.extend(0.0));
        let far = self.inverse.project_point3(clip.extend(1.0));
        Ray::new(near, far - near)
    }

    /// The point of the ground (Z = 0) under `pixel` of the viewport: where the cursor aims. `None` when the
    /// camera sees the ground edge-on (side view): no point of it is under a pixel.
    #[must_use]
    pub fn ground_point(&self, pixel: Vec2) -> Option<Vec3> {
        self.screen_ray(pixel).intersect_plane(Vec3::ZERO, Vec3::Z)
    }
}

#[cfg(test)]
mod tests {
    use fresnel_core::math::UVec2;

    use super::super::{Camera, CameraAngle, DEFAULT_VIEW_HEIGHT, REFERENCE_ASPECT};
    use super::*;

    /// Largest rounding error accepted on screen positions, in pixels.
    const PIXEL_TOLERANCE: f32 = 1e-2;
    /// Largest rounding error accepted on world positions, in meters.
    const WORLD_TOLERANCE: f32 = 1e-3;

    /// Window sizes of the targets: 16:9 (1080p, 4K), 16:10 (Steam Deck), 21:9 (ultrawide), 4:3, and a window
    /// squeezed to a strip.
    const VIEWPORTS: [UVec2; 6] = [
        UVec2::new(1920, 1080),
        UVec2::new(3840, 2160),
        UVec2::new(1280, 800),
        UVec2::new(3440, 1440),
        UVec2::new(1024, 768),
        UVec2::new(300, 1000),
    ];

    /// The angles that see the ground: all but the side view.
    const GROUND_ANGLES: [CameraAngle; 3] = [
        CameraAngle::DIMETRIC,
        CameraAngle::ISOMETRIC,
        CameraAngle::TOP_DOWN,
    ];

    /// A camera at `angle`, looking at a point off the origin so that offsets are not hidden.
    fn camera(angle: CameraAngle) -> Camera {
        Camera {
            target: Vec3::new(3.0, -2.0, 0.0),
            angle,
            view_height: DEFAULT_VIEW_HEIGHT,
        }
    }

    fn assert_pixels_near(actual: Vec2, expected: Vec2) {
        assert!(
            actual.abs_diff_eq(expected, PIXEL_TOLERANCE),
            "{actual} px is not {expected} px"
        );
    }

    fn assert_world_near(actual: Vec3, expected: Vec3) {
        assert!(
            actual.abs_diff_eq(expected, WORLD_TOLERANCE),
            "{actual} m is not {expected} m"
        );
    }

    /// Pixels between where the world's origin and `point` show, through `view`.
    fn screen_offset(view: &CameraView, point: Vec3) -> Vec2 {
        view.world_to_screen(point) - view.world_to_screen(Vec3::ZERO)
    }

    #[test]
    fn target_shows_exactly_at_the_center() {
        for angle in GROUND_ANGLES.into_iter().chain([CameraAngle::SIDE]) {
            for viewport in VIEWPORTS {
                let camera = camera(angle);
                let center = camera.view(viewport).world_to_screen(camera.target);
                assert_pixels_near(center, viewport.as_vec2() / 2.0);
            }
        }
    }

    #[test]
    fn clip_depth_grows_steadily_along_the_view() {
        for angle in GROUND_ANGLES.into_iter().chain([CameraAngle::SIDE]) {
            let camera = camera(angle);
            let view = camera.view(VIEWPORTS[0]);
            let depth = |point: Vec3| view.clip_depth(point);
            let forward = angle.axes().forward;
            let per_meter = view.clip_depth_per_meter();
            assert!(per_meter > 0.0, "farther is deeper");
            let behind = camera.target + forward * 3.5;
            let expected = depth(camera.target) + 3.5 * per_meter;
            assert!((depth(behind) - expected).abs() < 1e-6, "{angle:?}");
        }
    }

    #[test]
    fn panning_moves_the_world_smoothly() {
        let still = Vec3::new(2.3, 4.1, 0.7);
        let pan = Vec3::new(0.004, 0.013, 0.0);
        let before = camera(CameraAngle::DIMETRIC);
        let after = Camera {
            target: before.target + pan,
            ..before
        };
        let (before, after) = (before.view(VIEWPORTS[0]), after.view(VIEWPORTS[0]));
        // The pan is a fraction of a pixel: the world moves exactly as far as the target, not rounded away.
        assert_pixels_near(
            after.world_to_screen(still),
            before.world_to_screen(still - pan),
        );
    }

    #[test]
    fn ground_under_a_pixel_shows_at_that_pixel() {
        for angle in GROUND_ANGLES {
            for viewport in VIEWPORTS {
                let view = camera(angle).view(viewport);
                let size = viewport.as_vec2();
                for pixel in [Vec2::ZERO, size, size * Vec2::new(0.25, 0.8), size / 2.0] {
                    let ground = view.ground_point(pixel).expect("the ground is seen");
                    assert!(ground.z.abs() < WORLD_TOLERANCE);
                    assert_pixels_near(view.world_to_screen(ground), pixel);
                }
            }
        }
    }

    #[test]
    fn ground_point_shows_where_it_is_under_the_cursor() {
        for angle in GROUND_ANGLES {
            for viewport in VIEWPORTS {
                let view = camera(angle).view(viewport);
                for point in [
                    Vec3::ZERO,
                    Vec3::new(5.5, 1.25, 0.0),
                    Vec3::new(-4.0, 7.0, 0.0),
                ] {
                    let pixel = view.world_to_screen(point);
                    let ground = view.ground_point(pixel).expect("the ground is seen");
                    assert_world_near(ground, point);
                }
            }
        }
    }

    #[test]
    fn spheres_show_when_they_reach_into_the_view() {
        for angle in GROUND_ANGLES.into_iter().chain([CameraAngle::SIDE]) {
            for viewport in VIEWPORTS {
                let view = camera(angle).view(viewport);
                let axes = angle.axes();
                // The top-left corner of the view, 10 m beyond the nearest point drawn.
                let corner = view.screen_ray(Vec2::ZERO).point_at(10.0);
                assert!(
                    view.may_show_sphere(corner + axes.right - axes.up, 0.0),
                    "{angle:?}"
                );
                // 2 m off the left edge: shows only if it reaches back in.
                let left = corner - axes.right * 2.0 - axes.up * 3.0;
                assert!(view.may_show_sphere(left, 2.1), "{angle:?}");
                assert!(!view.may_show_sphere(left, 1.9), "{angle:?}");
            }
        }
    }

    #[test]
    fn side_view_sees_no_ground_point() {
        let view = camera(CameraAngle::SIDE).view(VIEWPORTS[0]);
        assert_eq!(view.ground_point(Vec2::new(100.0, 900.0)), None);
    }

    #[test]
    fn rays_go_along_the_view() {
        for angle in GROUND_ANGLES.into_iter().chain([CameraAngle::SIDE]) {
            let view = camera(angle).view(VIEWPORTS[0]);
            let ray = view.screen_ray(Vec2::new(10.0, 20.0));
            assert_world_near(ray.direction(), angle.axes().forward);
        }
    }

    #[test]
    fn dimetric_ground_squares_are_twice_as_wide_as_high() {
        let view = camera(CameraAngle::DIMETRIC).view(VIEWPORTS[0]);
        // The square's corners on the screen's horizontal and vertical diagonals.
        let width = screen_offset(&view, Vec3::X) - screen_offset(&view, Vec3::Y);
        let height = screen_offset(&view, Vec3::X + Vec3::Y);
        assert!(width.y.abs() < PIXEL_TOLERANCE && height.x.abs() < PIXEL_TOLERANCE);
        assert!((width.x.abs() / height.y.abs() - 2.0).abs() < PIXEL_TOLERANCE);
    }

    #[test]
    fn isometric_axes_look_equally_long() {
        let view = camera(CameraAngle::ISOMETRIC).view(VIEWPORTS[0]);
        let x = screen_offset(&view, Vec3::X).length();
        assert!((screen_offset(&view, Vec3::Y).length() - x).abs() < PIXEL_TOLERANCE);
        assert!((screen_offset(&view, Vec3::Z).length() - x).abs() < PIXEL_TOLERANCE);
    }

    #[test]
    fn top_down_shows_x_right_and_y_up() {
        let view = camera(CameraAngle::TOP_DOWN).view(VIEWPORTS[0]);
        let x = screen_offset(&view, Vec3::X);
        let y = screen_offset(&view, Vec3::Y);
        assert!(x.x > 0.0 && x.y.abs() < PIXEL_TOLERANCE);
        assert!(y.y < 0.0 && y.x.abs() < PIXEL_TOLERANCE);
    }

    #[test]
    fn side_view_shows_x_right_and_z_up() {
        let view = camera(CameraAngle::SIDE).view(VIEWPORTS[0]);
        let x = screen_offset(&view, Vec3::X);
        let z = screen_offset(&view, Vec3::Z);
        assert!(x.x > 0.0 && x.y.abs() < PIXEL_TOLERANCE);
        assert!(z.y < 0.0 && z.x.abs() < PIXEL_TOLERANCE);
    }

    /// Pixels per meter of the top-down view, through a viewport of `viewport` pixels.
    fn top_down_pixels_per_meter(view_height: f32, viewport: UVec2) -> f32 {
        let camera = Camera {
            view_height,
            ..camera(CameraAngle::TOP_DOWN)
        };
        screen_offset(&camera.view(viewport), Vec3::X).x
    }

    #[test]
    fn reference_area_always_fits() {
        for viewport in VIEWPORTS {
            let size = viewport.as_vec2();
            let pixels_per_meter = top_down_pixels_per_meter(DEFAULT_VIEW_HEIGHT, viewport);
            let visible = size / pixels_per_meter;
            // At least the reference area, exactly fitting one of its sides.
            let reference = Vec2::new(DEFAULT_VIEW_HEIGHT * REFERENCE_ASPECT, DEFAULT_VIEW_HEIGHT);
            assert!(
                visible.cmpge(reference - WORLD_TOLERANCE).all(),
                "{viewport}"
            );
            assert!(
                (visible - reference).abs().min_element() < WORLD_TOLERANCE,
                "{viewport}"
            );
        }
    }

    #[test]
    fn same_world_shows_at_every_resolution() {
        let full_hd = top_down_pixels_per_meter(DEFAULT_VIEW_HEIGHT, VIEWPORTS[0]);
        let ultra_hd = top_down_pixels_per_meter(DEFAULT_VIEW_HEIGHT, VIEWPORTS[1]);
        assert!((ultra_hd / full_hd - 2.0).abs() < PIXEL_TOLERANCE);
    }

    #[test]
    fn halving_the_view_height_zooms_in_twice() {
        let wide = top_down_pixels_per_meter(DEFAULT_VIEW_HEIGHT, VIEWPORTS[0]);
        let close = top_down_pixels_per_meter(DEFAULT_VIEW_HEIGHT / 2.0, VIEWPORTS[0]);
        assert!((close / wide - 2.0).abs() < PIXEL_TOLERANCE);
    }

    #[test]
    fn empty_viewport_counts_as_one_pixel() {
        let view = camera(CameraAngle::DIMETRIC).view(UVec2::ZERO);
        assert!(view.view_projection().is_finite());
        let center = view.world_to_screen(camera(CameraAngle::DIMETRIC).target);
        assert_pixels_near(center, Vec2::splat(0.5));
    }
}
