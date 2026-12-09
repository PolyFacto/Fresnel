//! Handles: how games name an asset of a given type, and the state of its loading.

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;

/// Names an asset of type `T` in the [`Assets<T>`](crate::Assets) that gave it: a small copyable index, valid
/// for the whole run (assets are never unloaded).
///
/// A handle of one type cannot name an asset of another: a `Handle<Texture>` is no `Handle<Scene>`.
pub struct Handle<T> {
    index: u32,
    /// `fn() -> T` rather than `T`: a handle owns no `T`, so it is `Send`, `Sync` and `Copy` whatever `T` is.
    _asset: PhantomData<fn() -> T>,
}

impl<T> Handle<T> {
    /// The handle of the asset `index`, as [`index`](Self::index) gives it.
    ///
    /// For code that stores handles as plain integers (sort keys, GPU data): an index that no [`Assets`] gave
    /// names no asset, or another one.
    ///
    /// [`Assets`]: crate::Assets
    #[must_use]
    pub const fn from_index(index: u32) -> Self {
        Self {
            index,
            _asset: PhantomData,
        }
    }

    /// Where the asset stands in its [`Assets`](crate::Assets), in the order they were first asked for.
    #[must_use]
    pub const fn index(self) -> u32 {
        self.index
    }
}

// Implemented by hand: deriving would require `T` itself to implement each trait.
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

impl<T> PartialOrd for Handle<T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<T> Ord for Handle<T> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.index.cmp(&other.index)
    }
}

impl<T> Hash for Handle<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.index.hash(state);
    }
}

impl<T> fmt::Debug for Handle<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Handle({})", self.index)
    }
}

/// Where the asset behind a [`Handle`] stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LoadState {
    /// Waiting to be read, being read, or being decoded, in the background.
    Loading,
    /// Loaded: [`Assets::get`](crate::Assets::get) gives it.
    Ready,
    /// Could not be loaded: the error was logged with the asset's path.
    Failed,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A type implementing none of the traits handles implement.
    struct Opaque;

    #[test]
    fn handles_compare_by_index_whatever_the_asset_type() {
        let (first, second) = (Handle::<Opaque>::from_index(1), Handle::from_index(2));
        assert_eq!(first, first.clone());
        assert!(first < second);
        assert_eq!(second.index(), 2);
        assert_eq!(format!("{second:?}"), "Handle(2)");
    }
}
