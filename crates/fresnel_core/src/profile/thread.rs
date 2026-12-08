//! Per-thread zone buffers and the registry through which the collector reaches them.
//!
//! Each thread registers a buffer the first time it opens a zone. Its zones are pushed under the buffer's own
//! mutex, which only the collector also takes, once per frame: the lock is uncontended in practice. The
//! registry keeps the buffer of an exited thread until its last zones have been collected.

use std::cell::Cell;
use std::mem;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::frame::ThreadProfile;
use super::ticks;
use super::zone::RawZone;
use crate::thread_label::ThreadLabel;

/// Zones completed by one thread and not collected yet.
#[derive(Debug)]
struct ThreadBuffer {
    label: String,
    zones: Mutex<Vec<RawZone>>,
}

/// Buffers of every thread that has recorded a zone, in registration order.
static THREADS: Mutex<Vec<Arc<ThreadBuffer>>> = Mutex::new(Vec::new());

/// The current thread's side of the profiler.
struct LocalState {
    buffer: Arc<ThreadBuffer>,
    /// Depth of the next zone opened on this thread.
    depth: Cell<u16>,
    /// `begin_order` of the next zone opened on this thread.
    next_begin_order: Cell<u64>,
}

impl LocalState {
    fn register() -> Self {
        ticks::init_anchor();
        let current = std::thread::current();
        let buffer = Arc::new(ThreadBuffer {
            label: ThreadLabel::of(&current).to_string(),
            zones: Mutex::new(Vec::new()),
        });
        lock(&THREADS).push(Arc::clone(&buffer));
        Self {
            buffer,
            depth: Cell::new(0),
            next_begin_order: Cell::new(0),
        }
    }
}

thread_local! {
    static LOCAL: LocalState = LocalState::register();
}

/// Position of a newly opened zone on its thread.
pub(crate) struct OpenedZone {
    pub(crate) depth: u16,
    pub(crate) begin_order: u64,
}

/// Opens a zone on the current thread: the zones opened until it closes become its children.
#[inline]
pub(crate) fn open_zone() -> OpenedZone {
    LOCAL
        .try_with(|local| {
            let depth = local.depth.get();
            let begin_order = local.next_begin_order.get();
            local.depth.set(depth.saturating_add(1));
            local.next_begin_order.set(begin_order.wrapping_add(1));
            OpenedZone { depth, begin_order }
        })
        // Only while the thread is being torn down; the zone is then dropped by `close_zone`.
        .unwrap_or(OpenedZone {
            depth: 0,
            begin_order: 0,
        })
}

/// Closes the zone `record` on the current thread and stores it for the next collection.
#[inline]
pub(crate) fn close_zone(record: RawZone) {
    // Fails only while the thread is being torn down: the zone is then lost, which is harmless.
    let _ = LOCAL.try_with(|local| {
        local.depth.set(record.depth());
        lock(&local.buffer.zones).push(record);
    });
}

/// Moves the raw zones of every registered thread into the `raw_zones` of `threads`, one entry per thread in
/// registration order.
///
/// Buffers are swapped, not copied: each thread gets back the cleared buffer it handed over one frame earlier,
/// so neither side allocates once warmed up, and the thread's lock is only held for the swap. Threads that
/// have exited are forgotten after this last collection.
pub(crate) fn drain_zones(threads: &mut Vec<ThreadProfile>) {
    let mut registry = lock(&THREADS);
    threads.resize_with(registry.len(), ThreadProfile::default);
    for (buffer, profile) in registry.iter().zip(threads.iter_mut()) {
        profile.label.clone_from(&buffer.label);
        profile.raw_zones.clear();
        mem::swap(&mut profile.raw_zones, &mut *lock(&buffer.zones));
    }
    // The registry holds the only other reference: the thread-local state that owned it has been dropped.
    registry.retain(|buffer| Arc::strong_count(buffer) > 1);
}

/// Locks `mutex`, even if another thread panicked while holding it: every critical section here leaves the
/// data consistent (a push, a swap).
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
