//! Columns: the contiguous array that holds one component of every entity of an archetype.
//!
//! A column is a `Vec<T>` behind the [`Column`] trait, so that an archetype holds columns of
//! different types side by side. The trait is called once per column, when an entity moves
//! between archetypes; iterating over a column goes through its `Vec<T>`, without any dynamic
//! dispatch per element.

use std::any::Any;

use crate::raw::SyncCell;

/// A type-erased contiguous array, one row per entity of its archetype.
///
/// `pub` only so that the sealed traits of the crate can name it: the module is private.
pub trait Column: Any + Send + Sync {
    /// Drops the value at `row`, and moves the last value into its place.
    fn swap_remove(&mut self, row: usize);

    /// Moves the value at `row` to the end of `dst`, and moves the last value into its place.
    ///
    /// # Panics
    ///
    /// Panics if `dst` does not hold the same type as `self`.
    fn move_row(&mut self, row: usize, dst: &mut dyn Column);

    /// Moves every value to the end of `dst`, in order, and leaves `self` empty.
    ///
    /// # Panics
    ///
    /// Panics if `dst` does not hold the same type as `self`.
    fn append_to(&mut self, dst: &mut dyn Column);

    /// Drops every value.
    fn clear(&mut self);

    /// The number of rows.
    fn len(&self) -> usize;
}

impl<T: Send + Sync + 'static> Column for Vec<T> {
    fn swap_remove(&mut self, row: usize) {
        drop(Vec::swap_remove(self, row));
    }

    fn move_row(&mut self, row: usize, dst: &mut dyn Column) {
        let value = Vec::swap_remove(self, row);
        typed_mut::<T>(dst).push(value);
    }

    fn append_to(&mut self, dst: &mut dyn Column) {
        typed_mut::<T>(dst).append(self);
    }

    fn clear(&mut self) {
        Vec::clear(self);
    }

    fn len(&self) -> usize {
        Vec::len(self)
    }
}

/// A column in a cell, so that the systems running at the same time can borrow the columns they
/// write through a shared world.
pub(crate) type ColumnCell = SyncCell<Box<dyn Column>>;

/// Makes an empty column of `T`.
pub(crate) fn new_column<T: Send + Sync + 'static>() -> Box<dyn Column> {
    Box::new(Vec::<T>::new())
}

/// The values of `column`, which holds `T`.
///
/// # Panics
///
/// Panics if `column` does not hold `T`: the archetypes pair each column with its type.
pub(crate) fn typed<T: 'static>(column: &dyn Column) -> &Vec<T> {
    let column: &dyn Any = column;
    column
        .downcast_ref()
        .expect("the column holds the type it was made for")
}

/// The values of `column`, which holds `T`, mutably.
///
/// # Panics
///
/// Panics if `column` does not hold `T`: the archetypes pair each column with its type.
pub(crate) fn typed_mut<T: 'static>(column: &mut dyn Column) -> &mut Vec<T> {
    let column: &mut dyn Any = column;
    column
        .downcast_mut()
        .expect("the column holds the type it was made for")
}
