//! The geometry of a grid: which cell a point falls in, and which band a cell belongs to.

use super::GroundPoint;

/// Fewest bands the cells are split into for the rebuild's second pass, which sorts each band on its own, when
/// the grid has enough rows: enough for every worker of the hardware targets to take a couple. A band holds a
/// power of two of rows, so that finding a row's band is a shift, not a division: there are fewer than twice as
/// many bands.
const MIN_BAND_COUNT: usize = 32;

/// Where the cells of a grid are, and how they are grouped into bands.
#[derive(Clone, Copy, Debug)]
pub(super) struct Layout {
    /// Corner of the first cell.
    min: GroundPoint,
    /// Inverse of the side of a cell, in cells per meter.
    cells_per_m: f32,
    pub(super) columns: usize,
    rows: usize,
    /// Rows in a band, as a power of two: whole consecutive rows, so that a band is a range of cells.
    rows_per_band_log2: u32,
}

impl Layout {
    /// The cells of side `cell_side_m` covering the rectangle from `min` to `max`.
    ///
    /// # Panics
    ///
    /// As [`SpatialGrid::new`](super::SpatialGrid::new).
    pub(super) fn new(min: GroundPoint, max: GroundPoint, cell_side_m: f32) -> Self {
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
        // Cell indices are stored as `u32`.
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
            rows_per_band_log2: (rows / MIN_BAND_COUNT).max(1).ilog2(),
        }
    }

    pub(super) fn cell_count(&self) -> usize {
        self.columns * self.rows
    }

    pub(super) fn band_count(&self) -> usize {
        self.rows.div_ceil(1 << self.rows_per_band_log2)
    }

    /// Cells in a band; the last band may have fewer.
    pub(super) fn cells_per_band(&self) -> usize {
        self.columns << self.rows_per_band_log2
    }

    /// Column and row of the cell holding `point`; points outside the grid go to the nearest cell.
    pub(super) fn cell_of(&self, point: GroundPoint) -> (usize, usize) {
        // `as` saturates: a coordinate below the minimum (or NaN) gives the first column or row.
        let column = ((point.x_m - self.min.x_m) * self.cells_per_m) as usize;
        let row = ((point.y_m - self.min.y_m) * self.cells_per_m) as usize;
        (column.min(self.columns - 1), row.min(self.rows - 1))
    }

    /// Index of the cell holding `point` (cells in row-major order), and of the band holding that cell.
    pub(super) fn cell_and_band(&self, point: GroundPoint) -> (usize, usize) {
        let (column, row) = self.cell_of(point);
        (row * self.columns + column, row >> self.rows_per_band_log2)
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

    /// A grid from (-2, 4) to (8, 9) with 2 m cells: 5 columns, 3 rows (the last reaching past 9).
    fn layout() -> Layout {
        Layout::new(point(-2.0, 4.0), point(8.0, 9.0), 2.0)
    }

    #[test]
    fn cells_cover_the_rectangle() {
        let layout = layout();
        assert_eq!((layout.columns, layout.rows), (5, 3));
        assert_eq!(layout.cell_of(point(-2.0, 4.0)), (0, 0));
        assert_eq!(layout.cell_of(point(1.9, 6.1)), (1, 1));
        assert_eq!(layout.cell_of(point(7.9, 8.9)), (4, 2));
    }

    #[test]
    fn points_outside_go_to_the_nearest_cell() {
        let layout = layout();
        assert_eq!(layout.cell_of(point(-50.0, 6.5)), (0, 1));
        assert_eq!(layout.cell_of(point(3.0, 1e9)), (2, 2));
        assert_eq!(layout.cell_of(point(f32::NAN, f32::NAN)), (0, 0));
    }

    #[test]
    fn bands_are_a_power_of_two_of_rows() {
        let layout = Layout::new(point(0.0, 0.0), point(10.0, 100.0), 1.0);
        // 100 rows in bands of 2 rows (100 / 32 = 3, down to a power of two): 50 bands of 20 cells.
        assert_eq!(layout.cells_per_band(), 20);
        assert_eq!(layout.band_count(), 50);
        assert_eq!(layout.cell_and_band(point(9.5, 1.5)), (19, 0));
        assert_eq!(layout.cell_and_band(point(0.5, 2.5)), (20, 1));
        assert_eq!(layout.cell_and_band(point(9.5, 99.5)), (999, 49));
    }

    #[test]
    fn small_grids_have_one_row_per_band() {
        let layout = Layout::new(point(0.0, 0.0), point(10.0, 5.0), 1.0);
        assert_eq!(layout.cells_per_band(), 10);
        assert_eq!(layout.band_count(), 5);
    }

    #[test]
    #[should_panic(expected = "positive finite")]
    fn zero_cell_side_is_rejected() {
        let _ = Layout::new(point(0.0, 0.0), point(1.0, 1.0), 0.0);
    }

    #[test]
    #[should_panic(expected = "below its minimum")]
    fn inverted_rectangle_is_rejected() {
        let _ = Layout::new(point(1.0, 0.0), point(0.0, 1.0), 1.0);
    }
}
