//! Synchronization primitives of the lock-free queue, replaced by `loom`'s models under `--cfg loom`.
//!
//! The queue only synchronizes through the items re-exported here, so `loom` can explore every interleaving of
//! its operations (`RUSTFLAGS="--cfg loom" cargo test -p fresnel_audio --lib --release`).

#[cfg(not(loom))]
pub(crate) use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[cfg(loom)]
pub(crate) use loom::{
    cell::UnsafeCell,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

/// [`std::cell::UnsafeCell`] with the access methods of `loom`'s, which checks that no two threads reach the
/// same cell at once.
#[cfg(not(loom))]
#[derive(Debug)]
pub(crate) struct UnsafeCell<T>(std::cell::UnsafeCell<T>);

#[cfg(not(loom))]
impl<T> UnsafeCell<T> {
    pub(crate) const fn new(value: T) -> Self {
        Self(std::cell::UnsafeCell::new(value))
    }

    /// Calls `f` with a pointer to the value: the caller makes sure no other thread reaches it meanwhile.
    pub(crate) fn with_mut<R>(&self, f: impl FnOnce(*mut T) -> R) -> R {
        f(self.0.get())
    }
}
