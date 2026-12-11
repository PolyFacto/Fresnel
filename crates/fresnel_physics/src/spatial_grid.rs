//! A uniform grid over the ground plane, bucketing points by cell.

mod layout;
mod rebuild;

use layout::Layout;
use rebuild::Staging;

/// A point of the ground plane, in meters (X and Y; Z is up and plays no part here).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GroundPoint {
    /// Coordinate along X, in meters.
    pub x_m: f32,
    /// Coordinate along Y, in meters.
    pub y_m: f32,
}

/// Points of the ground plane, bucketed by cell of a uniform grid: the points near a place are found by looking
/// at a few cells instead of every point (a broadphase).
///
/// The grid covers a rectangle cut into square cells. A point outside it goes to the nearest cell, so nothing is
/// ever lost: a grid a little too small only makes its border cells busier.
///
/// [`SpatialGrid::rebuild`] replaces every point, in parallel; [`SpatialGrid::runs_near`] then finds the points
/// around a place. The points of a cell keep the order they were given in: the grid's content depends on its
/// input only, never on the threads.
///
/// ```
/// use fresnel_jobs::JobSystem;
/// use fresnel_physics::{GroundPoint, SpatialGrid};
///
/// let jobs = JobSystem::new()?;
/// let corner = GroundPoint { x_m: 0.0, y_m: 0.0 };
/// let mut grid = SpatialGrid::new(corner, GroundPoint { x_m: 100.0, y_m: 100.0 }, 1.0);
/// let points = [
///     GroundPoint { x_m: 10.2, y_m: 10.7 },
///     GroundPoint { x_m: 10.9, y_m: 11.4 },
///     GroundPoint { x_m: 80.0, y_m: 30.0 },
/// ];
/// grid.rebuild(&jobs, &points);
///
/// // Candidates around (10.5, 11): the two first points, not the far one.
/// let near: Vec<GroundPoint> = grid
///     .runs_near(GroundPoint { x_m: 10.5, y_m: 11.0 }, 1.0)
///     .flatten()
///     .copied()
///     .collect();
/// assert_eq!(near, points[..2]);
/// # Ok::<(), fresnel_jobs::Error>(())
/// ```
pub struct SpatialGrid {
    layout: Layout,
    /// Index in `points` of each cell's first point, cells in row-major order; one more entry than cells, the
    /// last holding the number of points. The points of cell `c` are `points[cell_starts[c]..cell_starts[c + 1]]`.
    cell_starts: Vec<u32>,
    /// Every point, grouped by cell.
    points: Vec<GroundPoint>,
    /// Buffers of the rebuild, kept from one rebuild to the next.
    staging: Staging,
}

impl SpatialGrid {
    /// An empty grid covering the rectangle from `min` to `max`, cut into square cells of `cell_side_m` meters
    /// (the last column and row may reach past `max`).
    ///
    /// A cell side equal to the distance searched for keeps [`SpatialGrid::runs_near`] to 3 × 3 cells.
    ///
    /// # Panics
    ///
    /// If `cell_side_m` is not a positive finite number, if `max` is below `min` on either axis, or if the grid
    /// would have more than `u32::MAX` cells.
    #[must_use]
    pub fn new(min: GroundPoint, max: GroundPoint, cell_side_m: f32) -> Self {
        let layout = Layout::new(min, max, cell_side_m);
        Self {
            layout,
            cell_starts: vec![0; layout.cell_count() + 1],
            points: Vec::new(),
            staging: Staging::default(),
        }
    }

    /// The points that may lie within `radius_m` of `center`, as runs of consecutive cells: one slice per row of
    /// the cells covering the square around `center`.
    ///
    /// Every point closer than `radius_m` is in a run; runs also hold farther points, which the caller tells
    /// apart by their distance. A point at `center` itself is included.
    pub fn runs_near(
        &self,
        center: GroundPoint,
        radius_m: f32,
    ) -> impl Iterator<Item = &[GroundPoint]> {
        let cells = self.layout.cells;
        let rect = cells.covering(
            GroundPoint {
                x_m: center.x_m - radius_m,
                y_m: center.y_m - radius_m,
            },
            GroundPoint {
                x_m: center.x_m + radius_m,
                y_m: center.y_m + radius_m,
            },
        );
        let (first_column, last_column) = (*rect.columns.start(), *rect.columns.end());
        rect.rows.map(move |row| {
            // The cells of a row are consecutive in `points`: the cells of the run are one slice.
            let first = self.cell_starts[cells.index(first_column, row)] as usize;
            let end = self.cell_starts[cells.index(last_column, row) + 1] as usize;
            &self.points[first..end]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use fresnel_core::Rng;
    use fresnel_jobs::JobSystem;
    use std::num::NonZeroUsize;

    /// Side of the test grids, in meters.
    const SIDE_M: f32 = 40.0;
    /// Side of their cells, in meters.
    const CELL_SIDE_M: f32 = 1.0;
    /// Seed of the random points.
    const SEED: u64 = 0x6121D;
    /// Workers of the parallel rebuilds: more than one, whatever the machine running the tests.
    const PARALLEL_WORKERS: NonZeroUsize = NonZeroUsize::new(4).expect("4 is not zero");

    fn test_grid() -> SpatialGrid {
        SpatialGrid::new(
            GroundPoint::default(),
            GroundPoint {
                x_m: SIDE_M,
                y_m: SIDE_M,
            },
            CELL_SIDE_M,
        )
    }

    /// `count` points at random in the grid, plus a few outside it.
    fn random_points(count: usize) -> Vec<GroundPoint> {
        let mut rng = Rng::new(SEED, 0);
        let outside_m = SIDE_M * 0.5;
        (0..count)
            .map(|_| GroundPoint {
                x_m: rng.range_f32(-outside_m..SIDE_M + outside_m),
                y_m: rng.range_f32(-outside_m..SIDE_M + outside_m),
            })
            .collect()
    }

    /// Each cell's points, computed the obvious way: every point, in order, pushed into its cell.
    fn expected_cells(grid: &SpatialGrid, points: &[GroundPoint]) -> Vec<Vec<GroundPoint>> {
        let mut cells = vec![Vec::new(); grid.layout.cell_count()];
        for &point in points {
            cells[grid.layout.cell_and_band(point).0].push(point);
        }
        cells
    }

    /// Each cell's points, as the grid holds them.
    fn cells(grid: &SpatialGrid) -> Vec<Vec<GroundPoint>> {
        grid.cell_starts
            .windows(2)
            .map(|bounds| grid.points[bounds[0] as usize..bounds[1] as usize].to_vec())
            .collect()
    }

    fn rebuilt(workers: NonZeroUsize, points: &[GroundPoint]) -> SpatialGrid {
        let jobs =
            JobSystem::with_worker_count(workers).expect("the OS creates the worker threads");
        let mut grid = test_grid();
        grid.rebuild(&jobs, points);
        grid
    }

    #[test]
    fn rebuild_buckets_every_point_in_input_order() {
        // Enough points for several chunks, in every band.
        let points = random_points(10_000);
        let grid = rebuilt(PARALLEL_WORKERS, &points);
        assert!(cells(&grid) == expected_cells(&grid, &points));
    }

    #[test]
    fn rebuild_does_not_depend_on_the_workers() {
        let points = random_points(10_000);
        let single = rebuilt(NonZeroUsize::MIN, &points);
        let parallel = rebuilt(PARALLEL_WORKERS, &points);
        assert!(single.cell_starts == parallel.cell_starts);
        assert!(single.points == parallel.points);
    }

    #[test]
    fn rebuild_replaces_previous_points() {
        let jobs = JobSystem::with_worker_count(PARALLEL_WORKERS)
            .expect("the OS creates the worker threads");
        let mut grid = test_grid();
        grid.rebuild(&jobs, &random_points(5_000));
        let points = random_points(300);
        grid.rebuild(&jobs, &points);
        assert!(cells(&grid) == expected_cells(&grid, &points));
    }

    #[test]
    fn empty_rebuild_leaves_every_cell_empty() {
        let grid = rebuilt(PARALLEL_WORKERS, &[]);
        assert!(cells(&grid).iter().all(Vec::is_empty));
    }

    #[test]
    fn runs_near_hold_every_point_within_the_radius() {
        let points = random_points(2_000);
        let grid = rebuilt(PARALLEL_WORKERS, &points);
        let radius_m = 2.5;
        for &center in &points {
            let near: Vec<GroundPoint> = grid
                .runs_near(center, radius_m)
                .flatten()
                .copied()
                .collect();
            for &other in &points {
                let distance_m = (other.x_m - center.x_m).hypot(other.y_m - center.y_m);
                if distance_m < radius_m {
                    assert!(
                        near.contains(&other),
                        "{other:?} is near {center:?} but missed"
                    );
                }
            }
        }
    }
}
