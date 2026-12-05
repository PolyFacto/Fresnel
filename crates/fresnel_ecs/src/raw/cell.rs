//! The cell that lets the systems running at the same time borrow disjoint parts of one world.

use std::cell::UnsafeCell;

/// A value that threads holding a shared reference to it may borrow mutably, one at a time.
///
/// The columns of the archetypes and the resources of a world are stored in these cells: while a
/// schedule runs, the systems share the world, and each of them borrows mutably the columns and
/// the resources it writes. The schedule makes sure that no two systems borrow the same value
/// while one of them writes it (see [`borrow_mut`](Self::borrow_mut)).
pub struct SyncCell<T>(UnsafeCell<T>);

// SAFETY: a shared `SyncCell<T>` gives a `&T` to any thread, which needs `T: Sync`, and a `&mut T`
// to the one thread that holds it through `borrow_mut`, which needs `T: Send`. `borrow_mut` makes
// its caller guarantee that no other reference to the value exists meanwhile, so the threads never
// race on it.
unsafe impl<T: Send + Sync> Sync for SyncCell<T> {}

impl<T> SyncCell<T> {
    /// Puts `value` in a cell.
    pub(crate) fn new(value: T) -> Self {
        Self(UnsafeCell::new(value))
    }

    /// Takes the value out of the cell.
    pub(crate) fn into_inner(self) -> T {
        self.0.into_inner()
    }

    /// The value.
    pub(crate) fn get(&self) -> &T {
        // SAFETY: the callers of `borrow_mut` guarantee that no other reference to the value
        // exists while theirs lives, this one included: no `&mut T` exists while it lives.
        unsafe { &*self.0.get() }
    }

    /// The value, mutably, through the exclusive borrow of the cell.
    pub(crate) fn get_mut(&mut self) -> &mut T {
        self.0.get_mut()
    }

    /// The value, mutably, through a shared borrow of the cell.
    ///
    /// # Safety
    ///
    /// While the returned reference lives, no other reference to the value exists: no other
    /// `borrow_mut` and no `get`, on any thread.
    #[expect(
        clippy::mut_from_ref,
        reason = "the caller guarantees the borrow is unique, as with `UnsafeCell::get`"
    )]
    pub(crate) unsafe fn borrow_mut(&self) -> &mut T {
        // SAFETY: the caller guarantees that no other reference to the value exists while the
        // returned one lives.
        unsafe { &mut *self.0.get() }
    }
}
