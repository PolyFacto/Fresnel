//! The geometry of a uniform grid of square cells over the ground plane: which cell a point falls in, and which
//! cells a rectangle covers. Shared by the crate's grids, the points' [`SpatialGrid`](crate::SpatialGrid) and the
//! static world's triangles (ADR 0056).

use std::ops::RangeInclusive;

use crate::GroundPoint;

/// Square cells covering a rectangle of the ground plane, in row-major order.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cells {
    /// Corner of the first cell.
    min: GroundPoint,
    /// Inverse of the side of a cell, in cells per meter.
    cells_per_m: f32,
    columns: usize,
    rows: usize,
}

/// The cells covering a rectangle: a range of columns in each row of a range of rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CellRect {
    pub(crate) columns: RangeInclusive<usize>,
    pub(crate) rows: RangeInclusive<usize>,
}

impl Cells {
    /// The cells of side `cell_side_m` covering the rectangle from `min` to `max` (the last column and row may
    /// reach past `max`).
    ///
    /// # Panics
    ///
    /// If `cell_side_m` is not a positive finite number, if `max` is below `min` on either axis, or if there would
    /// be more than `u32::MAX` cells, which the grids index as `u32`.
    pub(crate) fn new(min: GroundPoint, max: GroundPoint, cell_side_m: f32) -> Self {
        assert!(
            cell_side_m.is_finite() && cell_side_m > 0.0,
            "a grid's cell side is a positive finite number of meters, not {cell_side_m}"
        );
        assert!(
            min.x_m <= max.x_m && min.y_m <= max.y_m,
            "a grid covers {min:?} to {max:?}: its maximum is below its minimum"
        );
        let columns = cells_along(max.x_m - min.x_m, cell_side_m);
        let rows = cells_along(max.y_m - min.y_m, cell_side_m);
        assert!(
            columns
                .checked_mul(rows)
                .is_some_and(|cells| u32::try_from(cells).is_ok()),
            "a grid of {columns} × {rows} cells has more than u32::MAX cells"
        );
        Self {
            min,
            cells_per_m: cell_side_m.recip(),
            columns,
            rows,
        }
    }

    /// The cells of side `cell_side_m` covering the rectangle from `min` to `max`, or of a side doubled as many
    /// times as needed for them to be at most `max_count`: a grid built from content stays small whatever
    /// the content.
    ///
    /// # Panics
    ///
    /// As [`new`](Self::new), and if `max_count` is zero.
    pub(crate) fn at_most(
        min: GroundPoint,
        max: GroundPoint,
        mut cell_side_m: f32,
        max_count: usize,
    ) -> Self {
        assert!(max_count > 0, "a grid has at least one cell");
        while cells_along(max.x_m - min.x_m, cell_side_m)
            .saturating_mul(cells_along(max.y_m - min.y_m, cell_side_m))
            > max_count
        {
            cell_side_m *= 2.0;
        }
        Self::new(min, max, cell_side_m)
    }

    pub(crate) fn columns(&self) -> usize {
        self.columns
    }

    pub(crate) fn rows(&self) -> usize {
        self.rows
    }

    pub(crate) fn count(&self) -> usize {
        self.columns * self.rows
    }

    /// Column and row of the cell holding `point`; points outside the grid go to the nearest cell.
    pub(crate) fn cell_of(&self, point: GroundPoint) -> (usize, usize) {
        // `as` saturates: a coordinate below the minimum (or NaN) gives the first column or row.
        let column = ((point.x_m - self.min.x_m) * self.cells_per_m) as usize;
        let row = ((point.y_m - self.min.y_m) * self.cells_per_m) as usize;
        (column.min(self.columns - 1), row.min(self.rows - 1))
    }

    /// Index of the cell at `column` and `row`, in row-major order.
    pub(crate) fn index(&self, column: usize, row: usize) -> usize {
        row * self.columns + column
    }

    /// The cells holding some point of the rectangle from `min` to `max`, as [`cell_of`](Self::cell_of) places
    /// them: a rectangle reaching outside the grid covers its nearest cells.
    pub(crate) fn covering(&self, min: GroundPoint, max: GroundPoint) -> CellRect {
        let (first_column, first_row) = self.cell_of(min);
        let (last_column, last_row) = self.cell_of(max);
        CellRect {
            columns: first_column..=last_column,
            rows: first_row..=last_row,
        }
    }
}

/// Cells of side `cell_side_m` needed to cover `length_m`: at least one.
fn cells_along(length_m: f32, cell_side_m: f32) -> usize {
    // `as` saturates: an absurdly long side is caught by the cell count check.
    (length_m / cell_side_m).ceil().max(1.0) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x_m: f32, y_m: f32) -> GroundPoint {
        GroundPoint { x_m, y_m }
    }

    /// From (-2, 4) to (8, 9) with 2 m cells: 5 columns, 3 rows (the last reaching past 9).
    fn cells() -> Cells {
        Cells::new(point(-2.0, 4.0), point(8.0, 9.0), 2.0)
    }

    #[test]
    fn cells_cover_the_rectangle() {
        let cells = cells();
        assert_eq!((cells.columns(), cells.rows()), (5, 3));
        assert_eq!(cells.cell_of(point(-2.0, 4.0)), (0, 0));
        assert_eq!(cells.cell_of(point(1.9, 6.1)), (1, 1));
        assert_eq!(cells.cell_of(point(7.9, 8.9)), (4, 2));
        assert_eq!(cells.index(4, 2), 14);
    }

    #[test]
    fn points_outside_go_to_the_nearest_cell() {
        let cells = cells();
        assert_eq!(cells.cell_of(point(-50.0, 6.5)), (0, 1));
        assert_eq!(cells.cell_of(point(3.0, 1e9)), (2, 2));
        assert_eq!(cells.cell_of(point(f32::NAN, f32::NAN)), (0, 0));
    }

    #[test]
    fn a_rectangle_covers_the_cells_of_its_corners_and_between() {
        let cells = cells();
        assert_eq!(
            cells.covering(point(-1.0, 5.0), point(3.5, 8.5)),
            CellRect {
                columns: 0..=2,
                rows: 0..=2,
            }
        );
        assert_eq!(
            cells.covering(point(-90.0, -90.0), point(-80.0, 4.5)),
            CellRect {
                columns: 0..=0,
                rows: 0..=0,
            }
        );
    }

    #[test]
    fn cells_grow_to_stay_few() {
        let cells = Cells::at_most(point(0.0, 0.0), point(10.0, 10.0), 1.0, 30);
        // 10 × 10 cells of 1 m are too many, 5 × 5 of 2 m are not.
        assert_eq!((cells.columns(), cells.rows()), (5, 5));
        let huge = Cells::at_most(point(-1e9, -1e9), point(1e9, 1e9), 0.25, 1 << 16);
        assert!(huge.count() <= 1 << 16);
    }

    #[test]
    #[should_panic(expected = "positive finite")]
    fn zero_cell_side_is_rejected() {
        let _ = Cells::new(point(0.0, 0.0), point(1.0, 1.0), 0.0);
    }

    #[test]
    #[should_panic(expected = "below its minimum")]
    fn inverted_rectangle_is_rejected() {
        let _ = Cells::new(point(1.0, 0.0), point(0.0, 1.0), 1.0);
    }
}
