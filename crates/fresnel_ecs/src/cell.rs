//! The one place where the storage hands out mutable access through a shared reference.
//!
//! Systems running in parallel all see the world through a shared `&World`, yet some of them write: two systems
//! may write different columns of the same table at the same time, which Rust's borrows cannot express. Each
//! column and each resource therefore lives in a [`SharedCell`], which hands out its value mutably through a
//! shared reference, under a contract its caller upholds. The scheduler upholds it by never running two
//! systems whose accesses conflict at the same time; a query borrowing the world exclusively upholds it
//! trivially.
//!
//! Everything else in the storage goes through `&` or `&mut` as usual.

use std::cell::UnsafeCell;

/// A value that can be borrowed mutably through a shared reference, by code that guarantees exclusive access.
///
/// `pub` only because columns appear, as cells, in the sealed traits of queries and bundles: its module is
/// private, so it cannot be named outside the crate.
pub struct SharedCell<T>(UnsafeCell<T>);

// SAFETY: through a shared reference, the cell only hands out `&T`, which may cross threads since `T: Sync`, or
// `&mut T` through `get_unchecked_mut`, whose caller guarantees that no other reference to the value exists
// meanwhile, as `&mut` would; moving that access to another thread is sound since `T: Send`.
unsafe impl<T: Send + Sync> Sync for SharedCell<T> {}

impl<T> SharedCell<T> {
    pub(crate) fn new(value: T) -> Self {
        Self(UnsafeCell::new(value))
    }

    /// The value, read.
    pub(crate) fn get(&self) -> &T {
        // SAFETY: a mutable reference handed out by `get_unchecked_mut` is exclusive by its caller's contract, so
        // none is alive while this shared one is.
        unsafe { &*self.0.get() }
    }

    /// The value, written through an exclusive reference to the cell.
    pub(crate) fn get_mut(&mut self) -> &mut T {
        self.0.get_mut()
    }

    /// The value, written through a shared reference to the cell.
    ///
    /// # Safety
    ///
    /// While the returned reference is alive, no other reference to the value may exist or be created: no other
    /// call to this function and no call to [`SharedCell::get`] on this cell, by any thread.
    #[allow(
        clippy::mut_from_ref,
        reason = "the caller guarantees exclusive access: see the safety contract"
    )]
    pub(crate) unsafe fn get_unchecked_mut(&self) -> &mut T {
        // SAFETY: the caller guarantees that this reference is the only one to the value while it lives.
        unsafe { &mut *self.0.get() }
    }
}
