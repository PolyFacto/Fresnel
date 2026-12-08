//! Synchronization primitives of the lock-free core, replaced by `loom`'s models under `--cfg loom`.
//!
//! The deque, the injector, the latches and the sleep protocol only synchronize through the items re-exported
//! here, so `loom` can explore every interleaving of their operations
//! (`RUSTFLAGS="--cfg loom" cargo test -p fresnel_jobs --lib --release`).

#[cfg(not(loom))]
pub(crate) use std::{
    hint::spin_loop,
    sync::Arc,
    sync::atomic::{AtomicBool, AtomicIsize, AtomicPtr, AtomicU8, AtomicUsize, Ordering, fence},
    thread::{Thread, current as current_thread, park, yield_now},
};

#[cfg(loom)]
pub(crate) use loom::{
    hint::spin_loop,
    sync::Arc,
    sync::atomic::{AtomicBool, AtomicIsize, AtomicPtr, AtomicU8, AtomicUsize, Ordering, fence},
    thread::{Thread, current as current_thread, park, yield_now},
};
