//! Items listed by the cells of a grid that their rectangles cover, built at once on one thread: the static
//! world's triangles, and the vertices its bake looks up by place.

use crate::cells::{CellRect, Cells};

/// Indices of items, listed in every cell their rectangle covers: one array grouped by cell, and the index of
/// each cell's first entry in another, as [`SpatialGrid`](crate::SpatialGrid) lays out its points. Each cell lists
/// its items in increasing order.
#[derive(Clone, Debug)]
pub(crate) struct CellLists {
    cells: Cells,
    /// Index in `items` of each cell's first entry, cells in row-major order; one more entry than cells, the last
    /// holding the number of entries.
    starts: Vec<u32>,
    /// The items of every cell, grouped by cell.
    items: Vec<u32>,
}

impl CellLists {
    /// Lists `count` items in `cells`, each in the cells of its rectangle, `rect_of(item)`.
    ///
    /// # Panics
    ///
    /// If the cells would list more than `u32::MAX` entries.
    pub(crate) fn new(cells: Cells, count: usize, rect_of: impl Fn(usize) -> CellRect) -> Self {
        // A counting sort: entries per cell, the first entry of each cell, then the items placed in order.
        let mut starts = vec![0u32; cells.count() + 1];
        for item in 0..count {
            for_each_cell(&cells, &rect_of(item), |cell| starts[cell + 1] += 1);
        }
        let mut total = 0u32;
        for start in &mut starts {
            total = total
                .checked_add(*start)
                .expect("a grid lists fewer than 2^32 entries");
            *start = total;
        }
        let mut next = starts.clone();
        let mut items = vec![0u32; total as usize];
        for item in 0..count {
            // Lossless: there are fewer entries than `u32::MAX`, so fewer items.
            let index = item as u32;
            for_each_cell(&cells, &rect_of(item), |cell| {
                items[next[cell] as usize] = index;
                next[cell] += 1;
            });
        }
        Self {
            cells,
            starts,
            items,
        }
    }

    /// The cells the items are listed in.
    pub(crate) fn cells(&self) -> &Cells {
        &self.cells
    }

    /// The items listed in the cell at `column` and `row`.
    pub(crate) fn items(&self, column: usize, row: usize) -> &[u32] {
        let cell = self.cells.index(column, row);
        &self.items[self.starts[cell] as usize..self.starts[cell + 1] as usize]
    }
}

/// Calls `visit` with the index of each cell of `rect`, in row-major order.
fn for_each_cell(cells: &Cells, rect: &CellRect, mut visit: impl FnMut(usize)) {
    for row in rect.rows.clone() {
        for column in rect.columns.clone() {
            visit(cells.index(column, row));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::GroundPoint;

    #[test]
    fn items_are_listed_in_every_cell_they_cover_in_order() {
        let cells = Cells::new(
            GroundPoint::default(),
            GroundPoint { x_m: 3.0, y_m: 2.0 },
            1.0,
        );
        let rects = [
            CellRect {
                columns: 0..=1,
                rows: 0..=1,
            },
            CellRect {
                columns: 1..=1,
                rows: 1..=1,
            },
            CellRect {
                columns: 2..=2,
                rows: 0..=0,
            },
        ];
        let lists = CellLists::new(cells, rects.len(), |item| rects[item].clone());
        assert_eq!(lists.items(0, 0), [0]);
        assert_eq!(lists.items(1, 1), [0, 1]);
        assert_eq!(lists.items(2, 0), [2]);
        assert!(lists.items(2, 1).is_empty());
    }
}
