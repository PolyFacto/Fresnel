//! Counting what a thread asks of the allocator, for the tests that check a path never allocates nor frees memory
//! (the audio mixer, the volumes' weights).
//!
//! A test binary installs [`CountingAllocator`] as its global allocator, then measures a closure with
//! [`allocator_calls`]:
//!
//! ```ignore
//! use fresnel_core::allocation_count::{CountingAllocator, allocator_calls};
//!
//! #[global_allocator]
//! static ALLOCATOR: CountingAllocator = CountingAllocator;
//!
//! assert_eq!(allocator_calls(|| warm_path()), 0);
//! ```

// The allocator forwards every call to the system's, which is `unsafe` by nature.
#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

/// The system's allocator, counting the allocations, frees and reallocations of the thread measured by
/// [`allocator_calls`]. Other threads, and the measuring thread outside [`allocator_calls`], are not counted.
pub struct CountingAllocator;

thread_local! {
    static IS_COUNTING: Cell<bool> = const { Cell::new(false) };
    static CALLS: Cell<usize> = const { Cell::new(0) };
}

/// Counts one call, if this thread is being measured.
fn count_call() {
    if IS_COUNTING.with(Cell::get) {
        CALLS.with(|calls| calls.set(calls.get() + 1));
    }
}

// SAFETY: every call is forwarded to the system allocator as it came; counting touches only thread-local cells
// of `const` initializers, which never allocate.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_call();
        // SAFETY: the caller's guarantees for `layout` are those of `System`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count_call();
        // SAFETY: `ptr` was allocated by `System` with `layout`, as the caller guarantees.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count_call();
        // SAFETY: as for `dealloc`, and `new_size` is valid as the caller guarantees.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

/// How many allocator calls `f` made on this thread, if [`CountingAllocator`] is the global allocator; 0
/// otherwise.
pub fn allocator_calls(f: impl FnOnce()) -> usize {
    CALLS.with(|calls| calls.set(0));
    IS_COUNTING.with(|counting| counting.set(true));
    f();
    IS_COUNTING.with(|counting| counting.set(false));
    CALLS.with(Cell::get)
}
