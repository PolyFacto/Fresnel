//! How a grid's cells are grouped into bands for the rebuild.

use super::GroundPoint;
use crate::cells::Cells;

/// Fewest bands the cells are split into for the rebuild's second pass, which sorts each band on its own, when
/// the grid has enough rows: enough for every worker of the hardware targets to take a couple. A band holds a
/// power of two of rows, so that finding a row's band is a shift, not a division: there are fewer than twice as
/// many bands.
const MIN_BAND_COUNT: usize = 32;

/// Where the cells of a grid are, and how they are grouped into bands.
#[derive(Clone, Copy, Debug)]
pub(super) struct Layout {
    pub(super) cells: Cells,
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
        let cells = Cells::new(min, max, cell_side_m);
        Self {
            cells,
            rows_per_band_log2: (cells.rows() / MIN_BAND_COUNT).max(1).ilog2(),
        }
    }

    pub(super) fn cell_count(&self) -> usize {
        self.cells.count()
    }

    pub(super) fn band_count(&self) -> usize {
        self.cells.rows().div_ceil(1 << self.rows_per_band_log2)
    }

    /// Cells in a band; the last band may have fewer.
    pub(super) fn cells_per_band(&self) -> usize {
        self.cells.columns() << self.rows_per_band_log2
    }

    /// Index of the cell holding `point` (cells in row-major order), and of the band holding that cell.
    pub(super) fn cell_and_band(&self, point: GroundPoint) -> (usize, usize) {
        let (column, row) = self.cells.cell_of(point);
        (
            self.cells.index(column, row),
            row >> self.rows_per_band_log2,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x_m: f32, y_m: f32) -> GroundPoint {
        GroundPoint { x_m, y_m }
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
}
