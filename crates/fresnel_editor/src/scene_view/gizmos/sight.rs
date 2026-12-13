//! The scene view as gizmos see it: where a point of the world shows on the screen, which point of the ground the
//! pointer is over, how far a drag went along a direction of the world; and the grid snapping what they change.

use egui::{Pos2, Vec2 as Size, vec2};
use fresnel_core::math::{Vec2, Vec3};
use fresnel_render::CameraView;

use super::super::ViewPlace;
use super::super::grid::Grid;

/// The shortest a direction of the world may show on the screen to be dragged along, as a share of a meter across
/// the view: shorter, it points at the camera, and a drag along it would leap.
const SHORTEST_SHARE: f32 = 0.2;
/// The step of angles while the grid snaps, in degrees.
const ANGLE_STEP_DEG: f32 = 15.0;
/// How many segments draw a circle: smooth at the gizmos' sizes.
const CIRCLE_SEGMENTS: usize = 64;

/// The view, its grid, and the point it looks at.
pub(in crate::scene_view) struct Sight<'a> {
    view: &'a CameraView,
    /// The view's rectangle, in points.
    rect: egui::Rect,
    pixels_per_point: f32,
    pub(super) grid: &'a Grid,
    /// The point of the world at the view's center: where gizmos of what stands nowhere (the sun) show.
    pub(super) target: Vec3,
}

impl<'a> Sight<'a> {
    /// The view at `place`, snapping to `grid`, looking at `target`.
    pub(in crate::scene_view) fn new(place: ViewPlace<'a>, grid: &'a Grid, target: Vec3) -> Self {
        let (view, rect, pixels_per_point) = place;
        Self {
            view,
            rect,
            pixels_per_point,
            grid,
            target,
        }
    }

    /// Where `point` of the world shows, in points.
    pub(in crate::scene_view) fn to_screen(&self, point: Vec3) -> Pos2 {
        let pixel = self.view.world_to_screen(point) / self.pixels_per_point;
        self.rect.min + vec2(pixel.x, pixel.y)
    }

    /// The point of the horizontal plane at `height` meters under `point` of the screen, in points. `None` when
    /// the camera sees the plane edge-on.
    pub(super) fn ground_under(&self, point: Pos2, height: f32) -> Option<Vec3> {
        let pixel =
            Vec2::new(point.x - self.rect.min.x, point.y - self.rect.min.y) * self.pixels_per_point;
        self.view
            .screen_ray(pixel)
            .intersect_plane(Vec3::new(0.0, 0.0, height), Vec3::Z)
    }

    /// How a meter along `direction` from `at` shows on the screen, in points.
    fn on_screen(&self, at: Vec3, direction: Vec3) -> Size {
        self.to_screen(at + direction) - self.to_screen(at)
    }

    /// Points a meter across the view shows on: the radius, on the screen, of a sphere of a meter. The camera is
    /// orthographic: the same everywhere.
    pub(super) fn points_per_meter(&self) -> f32 {
        self.on_screen(Vec3::ZERO, self.across()).length()
    }

    /// The way the camera looks, a unit vector of the world: what lies further along it lies behind.
    pub(super) fn forward(&self) -> Vec3 {
        self.view.screen_ray(Vec2::ZERO).direction()
    }

    /// The horizontal way across the view, towards its right, a unit vector of the world: a meter along it shows a
    /// meter long, never shortened by the angle.
    pub(super) fn across(&self) -> Vec3 {
        self.forward().cross(Vec3::Z).normalize_or_zero()
    }

    /// The height of the ground, in meters: the grid's plane, where things are placed.
    pub(super) fn ground_height(&self) -> f32 {
        self.grid.plane_m
    }

    /// The way `direction` goes on the screen from `at`, a unit vector, if it shows long enough to be dragged
    /// along.
    pub(super) fn way(&self, at: Vec3, direction: Vec3) -> Option<Size> {
        let shown = self.on_screen(at, direction);
        (shown.length() >= SHORTEST_SHARE * self.points_per_meter()).then(|| shown.normalized())
    }

    /// The meters along `direction` from `at` a drag from `from` to `to`, in points, went. `None` if the direction
    /// shows too short to be dragged along.
    pub(super) fn moved_along(
        &self,
        at: Vec3,
        direction: Vec3,
        from: Pos2,
        to: Pos2,
    ) -> Option<f32> {
        self.way(at, direction)?;
        let shown = self.on_screen(at, direction);
        Some((to - from).dot(shown) / shown.length_sq())
    }

    /// The circle of `radius_m` meters around `center` on the horizontal plane through it, as the screen shows it.
    pub(super) fn ground_circle(
        &self,
        center: Vec3,
        radius_m: f32,
    ) -> impl Iterator<Item = Pos2> + '_ {
        self.circle(center, (Vec3::X, Vec3::Y), radius_m)
    }

    /// The circle of `radius_m` meters around `center` on the plane of the unit vectors `across`, at right angles,
    /// as the screen shows it.
    pub(super) fn circle(
        &self,
        center: Vec3,
        across: (Vec3, Vec3),
        radius_m: f32,
    ) -> impl Iterator<Item = Pos2> + '_ {
        circle_angles().map(move |angle| {
            let (sin, cos) = angle.sin_cos();
            self.to_screen(center + (across.0 * cos + across.1 * sin) * radius_m)
        })
    }

    /// `degrees` on a step of angles if the grid snaps.
    pub(super) fn snap_angle(&self, degrees: f32) -> f32 {
        if self.grid.snaps {
            (degrees / ANGLE_STEP_DEG).round() * ANGLE_STEP_DEG
        } else {
            degrees
        }
    }
}

/// The circle of `radius` points around `center` on the screen.
pub(super) fn screen_circle(center: Pos2, radius: f32) -> impl Iterator<Item = Pos2> {
    circle_angles().map(move |angle| {
        let (sin, cos) = angle.sin_cos();
        center + vec2(cos, sin) * radius
    })
}

/// The angles of the corners of a circle's segments, in radians.
pub(super) fn circle_angles() -> impl Iterator<Item = f32> {
    (0..CIRCLE_SEGMENTS).map(|index| index as f32 * std::f32::consts::TAU / CIRCLE_SEGMENTS as f32)
}

#[cfg(test)]
pub(in crate::scene_view) mod tests {
    use egui::{Rect, pos2};
    use fresnel_core::math::UVec2;
    use fresnel_render::{Camera, CameraAngle};

    use super::*;
    use crate::scene_view::GridSettings;

    /// The view's rectangle, in points.
    pub(in crate::scene_view) const VIEW: Rect =
        Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 600.0));
    /// Largest rounding error accepted on world positions, in meters.
    pub(in crate::scene_view) const TOLERANCE: f32 = 1e-3;

    /// An isometric view of 800 × 600 pixels, a pixel to a point.
    pub(in crate::scene_view) fn view() -> CameraView {
        Camera {
            angle: CameraAngle::ISOMETRIC,
            ..Camera::default()
        }
        .view(UVec2::new(800, 600))
    }

    /// A grid of 1 m cells and 10 cm steps of heights, snapping.
    pub(in crate::scene_view) fn grid() -> Grid {
        Grid::new(GridSettings::default())
    }

    #[test]
    fn a_drag_along_an_axis_measures_meters_along_it() {
        let (view, grid) = (view(), grid());
        let sight = Sight::new((&view, VIEW, 1.0), &grid, Vec3::ZERO);
        let at = Vec3::new(1.0, 2.0, 0.0);
        let from = sight.to_screen(at);
        let to = sight.to_screen(at + Vec3::new(0.7, 0.0, 0.0));
        let moved = sight.moved_along(at, Vec3::X, from, to).expect("X shows");
        assert!((moved - 0.7).abs() < TOLERANCE, "{moved}");
        let ground = sight.ground_under(to, 0.0).expect("seen from above");
        assert!(
            ground.distance(Vec3::new(1.7, 2.0, 0.0)) < TOLERANCE,
            "{ground}"
        );
        assert!(sight.points_per_meter() > 0.0);
    }

    #[test]
    fn angles_snap_to_their_steps() {
        let (view, mut grid) = (view(), grid());
        assert_eq!(
            Sight::new((&view, VIEW, 1.0), &grid, Vec3::ZERO).snap_angle(52.0),
            45.0
        );
        grid.snaps = false;
        assert_eq!(
            Sight::new((&view, VIEW, 1.0), &grid, Vec3::ZERO).snap_angle(52.0),
            52.0
        );
    }
}
