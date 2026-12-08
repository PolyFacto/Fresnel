//! Process-wide logger state and the path every log call goes through.
//!
//! The cost of a filtered-out call is one relaxed atomic load and a comparison ([`is_enabled`]). Only calls
//! that pass it take a lock to apply the per-module filter, then format and write the record.

use std::cell::Cell;
use std::fmt;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{PoisonError, RwLock, RwLockReadGuard};
use std::thread;

use super::filter::Filter;
use super::level::{Level, LevelFilter, STATIC_MAX_LEVEL};
use super::output::Output;
use super::record::Record;
use super::timestamp::UtcTimestamp;
use crate::thread_label::ThreadLabel;

/// Most verbose level the installed filter lets through for any module; `Off` until [`install`] runs.
static MAX_LEVEL: AtomicU8 = AtomicU8::new(LevelFilter::Off as u8);
static FILTER: RwLock<Filter> = RwLock::new(Filter::new(LevelFilter::Off));
static OUTPUTS: RwLock<Vec<Output>> = RwLock::new(Vec::new());

thread_local! {
    /// Reused per thread to format messages without allocating once warmed up. Taken out of the cell while in
    /// use, so a message whose formatting itself logs gets a fresh buffer instead of a conflicting borrow.
    static MESSAGE_BUFFER: Cell<String> = const { Cell::new(String::new()) };
}

/// Replaces the process-wide filter and outputs.
pub(crate) fn install(filter: Filter, outputs: Vec<Output>) {
    let max_level = filter.max_level();
    *FILTER.write().unwrap_or_else(PoisonError::into_inner) = filter;
    *OUTPUTS.write().unwrap_or_else(PoisonError::into_inner) = outputs;
    MAX_LEVEL.store(max_level as u8, Ordering::Relaxed);
}

/// Whether a record of `level` may be emitted by some module: the cheap check done at every call site.
///
/// `#[inline]` lets the compile-time part fold away at call sites in other crates; the benchmark
/// `filtered_log` measures the resulting cost.
#[inline]
#[must_use]
pub fn is_enabled(level: Level) -> bool {
    STATIC_MAX_LEVEL.allows(level) && level as u8 <= MAX_LEVEL.load(Ordering::Relaxed)
}

/// Applies the per-module filter, then formats and writes the record to every output.
///
/// Records are formatted outside of any lock, so formatting code may itself log.
pub fn dispatch(level: Level, module_path: &str, message: fmt::Arguments<'_>) {
    if !read(&FILTER).is_enabled(level, module_path) {
        return;
    }
    let mut buffer = MESSAGE_BUFFER.try_with(Cell::take).unwrap_or_default();
    buffer.clear();
    // A `Display` implementation that fails leaves a truncated message, which is still worth writing.
    let _ = fmt::write(&mut buffer, message);
    let thread = thread::current();
    let record = Record {
        level,
        module_path,
        timestamp: UtcTimestamp::now(),
        thread: ThreadLabel::of(&thread),
        message: &buffer,
    };
    for output in read(&OUTPUTS).iter() {
        output.write(&record);
    }
    // Fails only while the thread is being torn down; the buffer is then simply dropped.
    let _ = MESSAGE_BUFFER.try_with(|cell| cell.set(buffer));
}

/// Read access that survives a panic in another thread: the state is replaced as a whole, so it is never
/// left half-updated.
fn read<T>(lock: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(PoisonError::into_inner)
}
