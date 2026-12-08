//! Putting idle workers to sleep and waking them, without locks.
//!
//! A worker that finds no work announces itself sleeping, checks one last time for work (and for what it
//! waits for), then parks its thread until another thread marks it awake. A thread that makes work available,
//! or sets something a worker waits for, then wakes a sleeping worker. Both sides write, then issue a
//! sequentially consistent fence, then read what the other side wrote: whatever the interleaving, at least one
//! of them sees the other, so a wake-up is never lost. Parking uses the OS primitive behind
//! `std::thread::park` (futex on Linux, `WaitOnAddress` on Windows), which takes no lock.

use std::sync::OnceLock;

use crate::sync::{AtomicU8, AtomicUsize, Ordering, Thread, current_thread, fence, park};

/// The worker is running or looking for work.
const AWAKE: u8 = 0;
/// The worker announced it is going to sleep, and stays asleep until a waker marks it [`AWAKE`].
const SLEEPING: u8 = 1;

#[derive(Debug)]
pub(crate) struct Sleep {
    workers: Box<[WorkerSleep]>,
    /// Workers in the [`SLEEPING`] state, so that making work available costs no scan when none sleeps.
    sleeping_count: AtomicUsize,
}

#[derive(Debug)]
struct WorkerSleep {
    state: AtomicU8,
    /// Set by the worker before it first sleeps, so it is always set when a waker reads it.
    thread: OnceLock<Thread>,
}

impl Sleep {
    pub(crate) fn new(worker_count: usize) -> Self {
        Self {
            workers: (0..worker_count)
                .map(|_| WorkerSleep {
                    state: AtomicU8::new(AWAKE),
                    thread: OnceLock::new(),
                })
                .collect(),
            sleeping_count: AtomicUsize::new(0),
        }
    }

    /// Records the calling thread as worker `index`. Called once, by the worker, before it can sleep.
    pub(crate) fn register_current_thread(&self, index: usize) {
        let is_first = self.workers[index].thread.set(current_thread()).is_ok();
        debug_assert!(is_first, "worker {index} registered twice");
    }

    /// Puts worker `index` to sleep, unless `last_check` finds something once the worker is announced
    /// sleeping: then the worker stays awake and the found value is returned. Otherwise, returns `None` once
    /// another thread has woken the worker.
    ///
    /// `last_check` must look for everything that can end the sleep (new work, a latch being set): its reads
    /// are ordered after the announcement, so whatever a waker published before waking is seen by either the
    /// check or the waker.
    pub(crate) fn sleep_unless<T>(
        &self,
        index: usize,
        last_check: impl FnOnce() -> Option<T>,
    ) -> Option<T> {
        let worker = &self.workers[index];
        self.sleeping_count.fetch_add(1, Ordering::SeqCst);
        worker.state.store(SLEEPING, Ordering::SeqCst);
        fence(Ordering::SeqCst);
        if let Some(found) = last_check() {
            // A waker may have marked the worker awake meanwhile; it then also adjusted the count.
            if self.try_mark_awake(index) {
                self.sleeping_count.fetch_sub(1, Ordering::SeqCst);
            }
            return Some(found);
        }
        // `park` may return spuriously, or because of an `unpark` from an earlier sleep: check the state.
        while worker.state.load(Ordering::Acquire) == SLEEPING {
            park();
        }
        None
    }

    /// Wakes one sleeping worker, if any. Called after making new work visible to other workers.
    ///
    /// Workers are tried from index `start` (any value: it is wrapped), so that callers spreading their starts
    /// spread the work: always starting from the same worker would leave the last ones asleep longest.
    pub(crate) fn wake_one(&self, start: usize) {
        fence(Ordering::SeqCst);
        if self.sleeping_count.load(Ordering::Relaxed) == 0 {
            return;
        }
        let worker_count = self.workers.len();
        for offset in 0..worker_count {
            if self.wake(start.wrapping_add(offset) % worker_count) {
                return;
            }
        }
    }

    /// Wakes worker `index` if it sleeps. Called after setting something it may be waiting for.
    pub(crate) fn wake_worker(&self, index: usize) {
        fence(Ordering::SeqCst);
        self.wake(index);
    }

    /// Wakes worker `index` if it sleeps; returns whether it did.
    fn wake(&self, index: usize) -> bool {
        if !self.try_mark_awake(index) {
            return false;
        }
        self.sleeping_count.fetch_sub(1, Ordering::SeqCst);
        self.workers[index]
            .thread
            .get()
            .expect("a worker registers its thread before it sleeps")
            .unpark();
        true
    }

    /// Moves worker `index` from sleeping to awake; only one thread can succeed per sleep.
    fn try_mark_awake(&self, index: usize) -> bool {
        self.workers[index]
            .state
            .compare_exchange(SLEEPING, AWAKE, Ordering::SeqCst, Ordering::Relaxed)
            .is_ok()
    }
}

#[cfg(all(test, loom))]
mod loom_tests {
    use super::*;
    use crate::sync::{Arc, AtomicBool};

    /// Sleeps worker 0 until `is_ready` is seen, checking it before sleeping as the workers do.
    fn sleep_until(sleep: &Sleep, is_ready: &AtomicBool) {
        sleep.register_current_thread(0);
        while !is_ready.load(Ordering::Relaxed) {
            let _ = sleep.sleep_unless(0, || is_ready.load(Ordering::Relaxed).then_some(()));
        }
    }

    /// Work published while the worker falls asleep always wakes it: the model fails on a deadlock otherwise.
    #[test]
    fn new_work_is_never_missed() {
        loom::model(|| {
            let sleep = Arc::new(Sleep::new(1));
            let has_work = Arc::new(AtomicBool::new(false));
            let worker = {
                let (sleep, has_work) = (Arc::clone(&sleep), Arc::clone(&has_work));
                loom::thread::spawn(move || sleep_until(&sleep, &has_work))
            };
            has_work.store(true, Ordering::Relaxed);
            sleep.wake_one(0);
            worker.join().expect("the worker does not panic");
        });
    }

    /// Same, for a waker that targets the worker (a latch being set).
    #[test]
    fn targeted_wake_is_never_missed() {
        loom::model(|| {
            let sleep = Arc::new(Sleep::new(1));
            let is_set = Arc::new(AtomicBool::new(false));
            let worker = {
                let (sleep, is_set) = (Arc::clone(&sleep), Arc::clone(&is_set));
                loom::thread::spawn(move || sleep_until(&sleep, &is_set))
            };
            is_set.store(true, Ordering::Release);
            sleep.wake_worker(0);
            worker.join().expect("the worker does not panic");
        });
    }
}
