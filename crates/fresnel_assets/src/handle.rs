//! Handles: the copyable references to the assets of an [`Assets`](crate::Assets).

use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;

/// A reference to an asset of type `T`, given by [`Assets::load`](crate::Assets::load).
///
/// A handle is an index: it can be copied, compared, hashed and stored in components. Loading the
/// same file as the same type gives the same handle. A handle is only meaningful for the
/// [`Assets`](crate::Assets) that made it.
pub struct Handle<T> {
    index: u32,
    // `fn() -> T` keeps the handle `Send`, `Sync` and `Copy` whatever `T` is.
    marker: PhantomData<fn() -> T>,
}

impl<T> Handle<T> {
    pub(crate) fn new(index: u32) -> Self {
        Self {
            index,
            marker: PhantomData,
        }
    }

    /// The index of the asset in its [`Assets`](crate::Assets).
    #[must_use]
    pub fn index(self) -> u32 {
        self.index
    }
}

// Written by hand: the derives would require `T` to implement each trait too.

impl<T> Clone for Handle<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Handle<T> {}

impl<T> PartialEq for Handle<T> {
    fn eq(&self, other: &Self) -> bool {
        self.index == other.index
    }
}

impl<T> Eq for Handle<T> {}

impl<T> Hash for Handle<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.index.hash(state);
    }
}

impl<T> fmt::Debug for Handle<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Handle").field(&self.index).finish()
    }
}
