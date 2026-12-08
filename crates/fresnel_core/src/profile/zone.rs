//! Timing zones: the guard created by [`profile_scope!`](crate::profile_scope) and the records it leaves.

use std::marker::PhantomData;

use super::thread;
use super::ticks::{self, TickScale};

/// One completed timing zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZoneRecord {
    name: &'static str,
    start_nanos: u64,
    duration_nanos: u64,
    depth: u16,
}

impl ZoneRecord {
    /// Name given to [`profile_scope!`](crate::profile_scope).
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// Start time, in nanoseconds on a process-wide monotonic clock shared by all threads.
    #[must_use]
    pub const fn start_nanos(&self) -> u64 {
        self.start_nanos
    }

    /// Time spent in the zone, children included, in nanoseconds.
    #[must_use]
    pub const fn duration_nanos(&self) -> u64 {
        self.duration_nanos
    }

    /// Nesting depth on its thread: 0 for a zone opened with no other zone open, parent depth + 1 otherwise.
    #[must_use]
    pub const fn depth(&self) -> u16 {
        self.depth
    }
}

/// A zone as recorded by its thread, with raw tick timestamps converted at collection.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RawZone {
    name: &'static str,
    start_ticks: u64,
    end_ticks: u64,
    depth: u16,
    /// Position of the zone's start among all zones started on its thread: orders zones exactly, even when
    /// several start within one tick.
    begin_order: u64,
}

impl RawZone {
    pub(crate) const fn depth(&self) -> u16 {
        self.depth
    }

    pub(crate) const fn begin_order(&self) -> u64 {
        self.begin_order
    }

    pub(crate) fn to_record(self, scale: &TickScale) -> ZoneRecord {
        ZoneRecord {
            name: self.name,
            start_nanos: scale.nanos_at(self.start_ticks),
            duration_nanos: scale.nanos_in(self.end_ticks.saturating_sub(self.start_ticks)),
            depth: self.depth,
        }
    }
}

/// Open zone: records a raw zone into its thread's buffer when dropped.
///
/// Not `Send`: a zone opens and closes on the same thread.
#[derive(Debug)]
#[must_use = "a zone ends when its guard is dropped"]
pub struct ZoneGuard {
    name: &'static str,
    start_ticks: u64,
    depth: u16,
    begin_order: u64,
    _same_thread: PhantomData<*const ()>,
}

impl ZoneGuard {
    /// Opens a zone named `name` on the current thread.
    #[inline]
    pub fn begin(name: &'static str) -> Self {
        let opened = thread::open_zone();
        Self {
            name,
            depth: opened.depth,
            begin_order: opened.begin_order,
            _same_thread: PhantomData,
            // Read last, so the zone's own bookkeeping is not part of its duration.
            start_ticks: ticks::read(),
        }
    }
}

impl Drop for ZoneGuard {
    #[inline]
    fn drop(&mut self) {
        let end_ticks = ticks::read();
        thread::close_zone(RawZone {
            name: self.name,
            start_ticks: self.start_ticks,
            end_ticks,
            depth: self.depth,
            begin_order: self.begin_order,
        });
    }
}
