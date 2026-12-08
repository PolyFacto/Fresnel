//! CPU profiling: timing zones and per-frame counters. Only compiled with the `profiling` feature.
//!
//! Engine and game code instrument themselves with [`profile_scope!`](crate::profile_scope),
//! [`profile_count!`](crate::profile_count) and [`profile_set!`](crate::profile_set). Each thread records the
//! zones it completes into its own buffer. Once per frame, the main loop calls [`collect_frame`], which moves
//! every thread's zones and every counter into a [`FrameProfile`] reused from frame to frame: the in-game
//! overlay, the editor panel and captures all read that structure.
//!
//! Once buffers have grown to a frame's needs, neither recording nor collecting allocates.
//!
//! Design notes: `docs/architecture/profiling.md`.

mod counter;
mod frame;
mod thread;
mod ticks;
mod zone;

pub use counter::CounterSample;
pub use frame::{FrameProfile, ThreadProfile, collect_frame};
pub use zone::ZoneRecord;

/// Implementation details of the profiling macros. Not part of the public API.
#[doc(hidden)]
pub mod __private {
    pub use super::counter::Counter;
    pub use super::zone::ZoneGuard;
}
