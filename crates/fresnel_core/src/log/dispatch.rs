//! Process-wide logger state and the path every log call goes through.
//!
//! The cost of a filtered-out call is one relaxed atomic load and a comparison ([`is_enabled`]). Only calls
//! that pass it take a lock to apply the per-module filter, then format and write the record.
//!
//! Records are dropped when they come from a thread that is already writing a record: this only happens
//! when an output panics while writing (the panic hook then logs from inside the write), and writing again
//! would wait forever on the locks that thread holds.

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
    /// Whether this thread is writing a record to the outputs, holding their locks.
    static IS_WRITING: Cell<bool> = const { Cell::new(false) };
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
    if read(&FILTER).is_enabled(level, module_path) {
        dispatch_unfiltered(level, module_path, message);
    }
}

/// Formats and writes the record to every output, whatever the filter: for records that must never be lost,
/// such as panics.
pub(crate) fn dispatch_unfiltered(level: Level, module_path: &str, message: fmt::Arguments<'_>) {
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
    if let Some(_writing) = WritingGuard::enter() {
        for output in read(&OUTPUTS).iter() {
            output.write(&record);
        }
    }
    // Fails only while the thread is being torn down; the buffer is then simply dropped.
    let _ = MESSAGE_BUFFER.try_with(|cell| cell.set(buffer));
}

/// Marks the current thread as writing a record until dropped, including when an output panics.
struct WritingGuard;

impl WritingGuard {
    /// Marks the thread as writing, or returns `None` if it already is.
    fn enter() -> Option<Self> {
        // While the thread is being torn down its state is unavailable: writing is then allowed, as a recursive
        // write would need an output to panic during that teardown.
        let was_writing = IS_WRITING.try_with(|is_writing| is_writing.replace(true));
        (!was_writing.unwrap_or(false)).then_some(Self)
    }
}

impl Drop for WritingGuard {
    fn drop(&mut self) {
        // Fails only while the thread is being torn down, when nothing will write from it again.
        let _ = IS_WRITING.try_with(|is_writing| is_writing.set(false));
    }
}

/// Read access that survives a panic in another thread: the state is replaced as a whole, so it is never
/// left half-updated.
fn read<T>(lock: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::panic;

    use super::*;

    #[test]
    fn thread_already_writing_cannot_write_again() {
        let writing = WritingGuard::enter().expect("the thread is not writing yet");
        assert!(WritingGuard::enter().is_none());
        drop(writing);
        assert!(WritingGuard::enter().is_some());
    }

    #[test]
    fn panic_while_writing_lets_the_thread_write_again() {
        let unwound = panic::catch_unwind(|| {
            let _writing = WritingGuard::enter();
            panic!("output failed while writing");
        });
        assert!(unwound.is_err());
        assert!(WritingGuard::enter().is_some());
    }
}
