//! Profiling: timing zones, per-frame counters and GPU timings. Only compiled with the `profiling` feature.
//!
//! Engine and game code instrument themselves with [`profile_scope!`](crate::profile_scope),
//! [`profile_count!`](crate::profile_count) and [`profile_set!`](crate::profile_set). Each thread records the
//! zones it completes into its own buffer. Once per frame, the main loop calls [`collect_frame`], which moves
//! every thread's zones and every counter into a [`FrameProfile`] reused from frame to frame: the in-game
//! overlay, the editor panel and captures all read that structure.
//!
//! The renderer adds the time the GPU spent in each render pass ([`record_gpu_zones`]), measured a few frames
//! earlier on the GPU's own clock.
//!
//! Once buffers have grown to a frame's needs, neither recording nor collecting allocates.
//!
//! Design notes: `docs/architecture/profiling.md`.

mod counter;
mod frame;
mod gpu;
mod thread;
mod ticks;
mod zone;

pub use counter::CounterSample;
pub use frame::{FrameProfile, ThreadProfile, collect_frame};
pub use gpu::{GpuZone, record_gpu_zones};
pub use zone::ZoneRecord;

use std::sync::{Mutex, MutexGuard, PoisonError};

/// Implementation details of the profiling macros. Not part of the public API.
#[doc(hidden)]
pub mod __private {
    pub use super::counter::Counter;
    pub use super::zone::ZoneGuard;
}

/// Locks `mutex`, even if another thread panicked while holding it: every critical section of the profiler
/// leaves the data consistent (a push, a swap, an insertion).
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
