//! Type-erased component columns.

use std::any::Any;

use crate::cell::SharedCell;
use crate::component::Component;

/// Why a column downcast cannot fail: every column of a table is created for, and only accessed as, its
/// component's type.
const COLUMN_TYPE_INVARIANT: &str =
    "a column is only accessed as the component type it was created for";

/// The values of one component for every entity of a table, contiguous and in row order.
///
/// Implemented by `Vec<C>` for every component `C`. Tables hold their columns as `Box<dyn Column>` and get the
/// typed vector back with [`typed`] and [`typed_mut`], so the storage needs no `unsafe` code. The trait carries
/// only the operations that move rows without knowing the type.
///
/// `pub` only because bundles write their components through it (see [`crate::bundle`]): its module is private,
/// so it cannot be named outside the crate.
pub trait Column: Any + Send + Sync {
    /// Drops the value at `row`, and moves the last value into its place.
    fn drop_row(&mut self, row: usize);

    /// Appends the value at `row` to `destination`, a column of the same component, and moves the last value
    /// into its place.
    fn move_row(&mut self, row: usize, destination: &mut dyn Column);
}

impl<C: Component> Column for Vec<C> {
    fn drop_row(&mut self, row: usize) {
        self.swap_remove(row);
    }

    fn move_row(&mut self, row: usize, destination: &mut dyn Column) {
        typed_mut::<C>(destination).push(self.swap_remove(row));
    }
}

/// A column as a table holds it: systems running in parallel may write different columns of one table (see
/// [`crate::cell`]).
///
/// `pub` only because bundles write their components through it (see [`crate::bundle`]): its module is private,
/// so it cannot be named outside the crate.
pub type ColumnCell = SharedCell<Box<dyn Column>>;

/// An empty column for `C`.
pub(crate) fn new_column<C: Component>() -> ColumnCell {
    SharedCell::new(Box::new(Vec::<C>::new()))
}

/// The values of `column`, a column of `C`.
pub(crate) fn typed<C: Component>(column: &dyn Column) -> &Vec<C> {
    let column: &dyn Any = column;
    column.downcast_ref().expect(COLUMN_TYPE_INVARIANT)
}

/// The values of `column`, a column of `C`.
pub(crate) fn typed_mut<C: Component>(column: &mut dyn Column) -> &mut Vec<C> {
    let column: &mut dyn Any = column;
    column.downcast_mut().expect(COLUMN_TYPE_INVARIANT)
}
