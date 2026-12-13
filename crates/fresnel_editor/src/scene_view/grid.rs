//! The grid of the scene view: an editing aid, not a constraint of the game. Things are placed on a horizontal
//! plane, at a height of its own; with snapping, their origin lands on the centers of the grid's cells (pieces of a
//! kit, one cell each, then meet edge to edge) and heights change by steps. The renderer draws its lines and the
//! world's axes on the scene ([`SceneGrid`], ADR 0077); the editor outlines the cell things are placed in.

use egui::{Color32, Painter, Rect, Shape, Stroke, vec2};
use fresnel_core::math::{Vec2, Vec3};
use fresnel_render::{CameraView, SceneGrid};

/// The width of the outline of the cell things are placed in, in points.
const CELL_WIDTH: f32 = 2.0;

/// How the editor's grid is set up at first: the game's editor binary gives its kit's sizes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridSettings {
    /// The side of a cell, in meters: a piece of the game's kit (1 m for the mini golf's).
    pub step_m: f32,
    /// The step of heights, in meters: the rise of the kit's slopes (10 cm for the mini golf's).
    pub height_step_m: f32,
}

impl Default for GridSettings {
    fn default() -> Self {
        Self {
            step_m: 1.0,
            height_step_m: 0.1,
        }
    }
}

/// The scene view's grid as the developer sets it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Grid {
    pub(crate) settings: GridSettings,
    /// Whether the grid shows while nothing is placed: at first, it does.
    pub(crate) is_shown: bool,
    /// Whether places and heights snap to the grid.
    pub(crate) snaps: bool,
    /// The height of the plane things are placed on, in meters.
    pub(crate) plane_m: f32,
}

impl Grid {
    pub(crate) fn new(settings: GridSettings) -> Self {
        Self {
            settings,
            is_shown: true,
            snaps: true,
            plane_m: 0.0,
        }
    }

    /// The point of the plane under `pixel` of `view`, snapped to a cell's center if the grid snaps. `None` when
    /// the camera sees the plane edge-on.
    pub(crate) fn place_under(&self, view: &CameraView, pixel: Vec2) -> Option<Vec3> {
        let point = view
            .screen_ray(pixel)
            .intersect_plane(Vec3::new(0.0, 0.0, self.plane_m), Vec3::Z)?;
        Some(self.snap(point))
    }

    /// `point` on the plane, at a cell's center if the grid snaps.
    fn snap(&self, point: Vec3) -> Vec3 {
        if self.snaps {
            self.snap_to_cells(point)
        } else {
            point.truncate().extend(self.plane_m)
        }
    }

    /// `length`, in meters (a height, a size, a range), on a step of heights if the grid snaps.
    pub(crate) fn snap_length(&self, length: f32) -> f32 {
        let step = self.settings.height_step_m;
        if self.snaps && step > 0.0 {
            (length / step).round() * step
        } else {
            length
        }
    }

    /// `offset`, in meters, by whole cells along the ground and steps of heights upwards if the grid snaps: what
    /// stood on cells' centers stays there.
    pub(crate) fn snap_offset(&self, offset: Vec3) -> Vec3 {
        let step = self.settings.step_m;
        let ground = if self.snaps && step > 0.0 {
            (offset.truncate() / step).round() * step
        } else {
            offset.truncate()
        };
        ground.extend(self.snap_length(offset.z))
    }

    /// What the renderer draws of the grid: its lines on the plane.
    pub(crate) fn lines(&self) -> SceneGrid {
        SceneGrid {
            plane_m: self.plane_m,
            step_m: self.settings.step_m,
        }
    }

    /// Outlines the cell of `cell`, on the plane, in `color`, with `painter`, over the view `rect`, in points, seen
    /// through `view`, of `pixels_per_point`.
    pub(crate) fn paint_cell(
        &self,
        painter: &Painter,
        (view, rect, pixels_per_point): (&CameraView, Rect, f32),
        cell: Vec3,
        color: Color32,
    ) {
        let half = self.settings.step_m / 2.0;
        if half <= 0.0 {
            return;
        }
        let corners = [(-half, -half), (half, -half), (half, half), (-half, half)]
            .map(|(x, y)| {
                let pixel = view.world_to_screen(cell + Vec3::new(x, y, 0.0)) / pixels_per_point;
                rect.min + vec2(pixel.x, pixel.y)
            })
            .to_vec();
        painter.add(Shape::closed_line(corners, Stroke::new(CELL_WIDTH, color)));
    }

    /// The center of the cell holding `point`, on the plane; `point` on the plane without a step.
    fn snap_to_cells(&self, point: Vec3) -> Vec3 {
        let step = self.settings.step_m;
        let ground = if step > 0.0 {
            (point.truncate() / step).round() * step
        } else {
            point.truncate()
        };
        ground.extend(self.plane_m)
    }
}

#[cfg(test)]
mod tests {
    use fresnel_core::math::UVec2;
    use fresnel_render::{Camera, CameraAngle};

    use super::*;

    const VIEWPORT: UVec2 = UVec2::new(800, 600);
    /// Largest rounding error accepted on world positions, in meters.
    const TOLERANCE: f32 = 1e-3;

    fn view() -> CameraView {
        Camera {
            angle: CameraAngle::ISOMETRIC,
            ..Camera::default()
        }
        .view(VIEWPORT)
    }

    #[test]
    fn places_snap_to_the_cells_centers_on_the_plane() {
        let mut grid = Grid::new(GridSettings::default());
        grid.plane_m = 0.5;
        let view = view();
        let aimed = Vec3::new(2.3, -1.6, 0.5);
        let pixel = view.world_to_screen(aimed);
        let snapped = grid.place_under(&view, pixel).expect("the plane is seen");
        assert!(
            snapped.distance(Vec3::new(2.0, -2.0, 0.5)) < TOLERANCE,
            "{snapped}"
        );
        grid.snaps = false;
        let free = grid.place_under(&view, pixel).expect("the plane is seen");
        assert!(free.distance(aimed) < TOLERANCE, "{free}");
    }

    #[test]
    fn lengths_snap_to_steps_of_heights_and_offsets_to_whole_cells() {
        let mut grid = Grid::new(GridSettings::default());
        assert!((grid.snap_length(0.26) - 0.3).abs() < TOLERANCE);
        let snapped = grid.snap_offset(Vec3::new(1.4, -0.6, 0.26));
        assert!(
            snapped.distance(Vec3::new(1.0, -1.0, 0.3)) < TOLERANCE,
            "{snapped}"
        );
        grid.snaps = false;
        assert_eq!(grid.snap_length(0.26), 0.26);
        assert_eq!(
            grid.snap_offset(Vec3::new(1.4, -0.6, 0.26)),
            Vec3::new(1.4, -0.6, 0.26)
        );
    }
}
