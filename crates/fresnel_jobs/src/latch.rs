//! Latches: one-shot signals that a job, a scope or a graph has finished, waking whoever waits for it.
//!
//! The waiter often owns the latch on its stack and returns as soon as it sees it set, freeing it. Setting a
//! latch therefore reads everything it needs first, and touches nothing of the latch after the store that
//! makes it visible. For the same reason, `set` and `decrement` take raw pointers rather than `&self`: a
//! reference argument must stay valid for the whole call, which the waiter does not guarantee.

use crate::sleep::Sleep;
use crate::sync::{AtomicBool, AtomicUsize, Ordering, Thread, current_thread, park, spin_loop};

/// Checks of a latch a blocked external thread makes before parking: most jobs it waits for are short, and
/// parking then waking costs tens of microseconds. A single check under `loom`, where every spin is one more
/// interleaving to explore.
const BLOCKING_SPIN_COUNT: u32 = if cfg!(loom) { 1 } else { 1_000 };

/// Who waits on a latch, and so must be woken when it is set.
#[derive(Debug)]
enum Waiter {
    /// A worker of the pool, which helps with other jobs while it waits (see `WorkerThread::wait_until`).
    Worker(usize),
    /// A thread outside the pool, blocked in [`Latch::wait_blocking`].
    Thread(Thread),
}

#[derive(Debug)]
pub(crate) struct Latch {
    is_set: AtomicBool,
    waiter: Waiter,
}

impl Latch {
    /// A latch that worker `index` waits for.
    pub(crate) fn for_worker(index: usize) -> Self {
        Self {
            is_set: AtomicBool::new(false),
            waiter: Waiter::Worker(index),
        }
    }

    /// A latch that the calling thread, outside the pool, waits for with [`Latch::wait_blocking`].
    pub(crate) fn for_current_thread() -> Self {
        Self {
            is_set: AtomicBool::new(false),
            waiter: Waiter::Thread(current_thread()),
        }
    }

    /// Whether the latch is set. Once it is, everything written before [`Latch::set`] is visible.
    pub(crate) fn is_set(&self) -> bool {
        self.is_set.load(Ordering::Acquire)
    }

    /// Sets the latch and wakes its waiter.
    ///
    /// # Safety
    ///
    /// `latch` must point to a live latch, set at most once. The waiter may free it as soon as it is set: the
    /// caller must not use it after this call.
    pub(crate) unsafe fn set(latch: *const Self, sleep: &Sleep) {
        // SAFETY: the latch is alive until the store below (contract of this function).
        let latch = unsafe { &*latch };
        match &latch.waiter {
            Waiter::Worker(index) => {
                let index = *index;
                latch.is_set.store(true, Ordering::Release);
                sleep.wake_worker(index);
            }
            Waiter::Thread(thread) => {
                let thread = thread.clone();
                latch.is_set.store(true, Ordering::Release);
                thread.unpark();
            }
        }
    }

    /// Blocks the calling thread, which must be the one that created the latch with
    /// [`Latch::for_current_thread`], until the latch is set.
    pub(crate) fn wait_blocking(&self) {
        debug_assert!(
            matches!(self.waiter, Waiter::Thread(_)),
            "workers wait by helping, not by blocking"
        );
        for _ in 0..BLOCKING_SPIN_COUNT {
            if self.is_set() {
                return;
            }
            spin_loop();
        }
        // An `unpark` that comes before `park` makes it return at once, so the wake-up cannot be lost; `park`
        // may also return spuriously, hence the loop.
        while !self.is_set() {
            park();
        }
    }
}

/// A latch set when a counter of pending jobs drops to zero: the end of a scope or of a task graph run.
#[derive(Debug)]
pub(crate) struct CountLatch {
    pending: AtomicUsize,
    latch: Latch,
}

impl CountLatch {
    /// A latch for `pending` jobs (at least one), that `latch`'s waiter waits for.
    pub(crate) fn new(pending: usize, latch: Latch) -> Self {
        Self {
            pending: AtomicUsize::new(pending),
            latch,
        }
    }

    /// Adds a pending job. The count must not have reached zero yet: the caller holds one of the counts.
    pub(crate) fn increment(&self) {
        self.pending.fetch_add(1, Ordering::Relaxed);
    }

    /// Marks one pending job as done, setting the latch when it was the last.
    ///
    /// # Safety
    ///
    /// `count_latch` must point to a live count latch whose count includes the caller's job. It may be freed
    /// as soon as its count reaches zero: the caller must not use it after this call.
    pub(crate) unsafe fn decrement(count_latch: *const Self, sleep: &Sleep) {
        // SAFETY: the latch is alive while the caller's job is counted (contract of this function).
        let count_latch = unsafe { &*count_latch };
        // `AcqRel`: the last job acquires every other job's writes, then releases them all through the latch.
        if count_latch.pending.fetch_sub(1, Ordering::AcqRel) == 1 {
            // SAFETY: the count was the caller's, so the latch is alive and was not set yet.
            unsafe { Latch::set(&raw const count_latch.latch, sleep) };
        }
    }

    pub(crate) const fn latch(&self) -> &Latch {
        &self.latch
    }
}

#[cfg(all(test, loom))]
mod loom_tests {
    use super::*;
    use crate::sync::Arc;

    /// A worker waiting on a latch sleeps and is always woken when another thread sets it.
    #[test]
    fn worker_waiting_on_a_latch_is_woken() {
        loom::model(|| {
            let sleep = Arc::new(Sleep::new(1));
            let latch = Arc::new(Latch::for_worker(0));
            let worker = {
                let (sleep, latch) = (Arc::clone(&sleep), Arc::clone(&latch));
                loom::thread::spawn(move || {
                    sleep.register_current_thread(0);
                    while !latch.is_set() {
                        let _ = sleep.sleep_unless(0, || latch.is_set().then_some(()));
                    }
                })
            };
            // SAFETY: the `Arc` keeps the latch alive, and it is set once.
            unsafe { Latch::set(&raw const *latch, &sleep) };
            worker.join().expect("the worker does not panic");
        });
    }

    /// An external thread blocked on a latch is always woken when a worker sets it.
    #[test]
    fn blocked_thread_is_woken() {
        loom::model(|| {
            let sleep = Arc::new(Sleep::new(1));
            let latch = Arc::new(Latch::for_current_thread());
            let setter = {
                let (sleep, latch) = (Arc::clone(&sleep), Arc::clone(&latch));
                // SAFETY: the `Arc` keeps the latch alive, and it is set once.
                loom::thread::spawn(move || unsafe { Latch::set(&raw const *latch, &sleep) })
            };
            latch.wait_blocking();
            setter.join().expect("the setter does not panic");
        });
    }

    /// The last of several concurrent decrements sets the latch, once.
    #[test]
    fn last_decrement_sets_the_latch() {
        loom::model(|| {
            let sleep = Arc::new(Sleep::new(1));
            let count_latch = Arc::new(CountLatch::new(2, Latch::for_current_thread()));
            let other = {
                let (sleep, count_latch) = (Arc::clone(&sleep), Arc::clone(&count_latch));
                // SAFETY: the `Arc` keeps the latch alive; this thread owns one of the two counts.
                loom::thread::spawn(move || unsafe {
                    CountLatch::decrement(&raw const *count_latch, &sleep)
                })
            };
            // SAFETY: as above, for the other count.
            unsafe { CountLatch::decrement(&raw const *count_latch, &sleep) };
            count_latch.latch().wait_blocking();
            other.join().expect("the other thread does not panic");
        });
    }
}
