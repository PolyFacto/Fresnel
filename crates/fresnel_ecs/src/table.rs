//! Tables: the rows of one archetype, one contiguous column per component.

use crate::column::Column;
use crate::entity::Entity;

/// The entities of one archetype and their components, in rows.
///
/// Row `r` is the entity `entities[r]` and the value at index `r` of every column. Removing a row moves the last
/// one into its place (swap-remove), so rows stay contiguous; the caller updates the location of the entity that
/// moved.
///
/// `pub` only because queries reach it through their sealed traits (see [`crate::Query`]): its module is
/// private, so it cannot be named outside the crate.
pub struct Table {
    entities: Vec<Entity>,
    columns: Box<[Box<dyn Column>]>,
}

/// Result of moving a row from one table to another.
pub(crate) struct MovedRow {
    /// Row of the moved entity in the destination table.
    pub(crate) destination_row: usize,
    /// The entity that took the moved entity's place in the source table, if any.
    pub(crate) replacement: Option<Entity>,
}

impl Table {
    /// An empty table with these columns.
    pub(crate) fn new(columns: Box<[Box<dyn Column>]>) -> Self {
        Self {
            entities: Vec::new(),
            columns,
        }
    }

    /// Number of rows.
    pub(crate) fn len(&self) -> usize {
        self.entities.len()
    }

    /// The entity of each row.
    pub(crate) fn entities(&self) -> &[Entity] {
        &self.entities
    }

    /// The entity of each row, and the columns, borrowed together.
    pub(crate) fn parts_mut(&mut self) -> (&[Entity], &mut [Box<dyn Column>]) {
        (&self.entities, &mut self.columns)
    }

    /// Column `index`.
    pub(crate) fn column(&self, index: usize) -> &dyn Column {
        &*self.columns[index]
    }

    /// Column `index`.
    pub(crate) fn column_mut(&mut self, index: usize) -> &mut dyn Column {
        &mut *self.columns[index]
    }

    /// Appends a row for `entity` and returns the columns, to which the caller pushes one value each.
    pub(crate) fn push_row(&mut self, entity: Entity) -> &mut [Box<dyn Column>] {
        self.entities.push(entity);
        &mut self.columns
    }

    /// Drops the values of `row` and returns the entity moved into its place, if any.
    pub(crate) fn drop_row(&mut self, row: usize) -> Option<Entity> {
        for column in &mut self.columns {
            column.drop_row(row);
        }
        self.swap_remove_entity(row)
    }

    /// Moves `row` to the end of `destination`: column `c` of this table goes to column
    /// `destination_column(c)` of `destination`.
    ///
    /// A column mapped to `None` is skipped: the caller has already taken its value out of `row` (swap-removed
    /// it), as when a component is removed. Destination columns that no source column maps to are left one value
    /// short: the caller pushes it, as when a component is inserted.
    pub(crate) fn move_row(
        &mut self,
        row: usize,
        destination: &mut Self,
        destination_column: impl Fn(usize) -> Option<usize>,
    ) -> MovedRow {
        for (index, column) in self.columns.iter_mut().enumerate() {
            if let Some(destination_index) = destination_column(index) {
                column.move_row(row, destination.column_mut(destination_index));
            }
        }
        let entity = self.entities[row];
        let replacement = self.swap_remove_entity(row);
        destination.entities.push(entity);
        MovedRow {
            destination_row: destination.len() - 1,
            replacement,
        }
    }

    /// Removes the entity of `row` and returns the one moved into its place, if any.
    fn swap_remove_entity(&mut self, row: usize) -> Option<Entity> {
        self.entities.swap_remove(row);
        self.entities.get(row).copied()
    }
}
