//! Work-stealing deque: the queue of jobs of one worker thread.
//!
//! The worker that owns the deque pushes and pops jobs at the bottom, last in first out, so the
//! data of the job it just pushed is still in its cache when it runs it. Other threads steal
//! jobs at the top, first in first out: they take the oldest jobs, which tend to be the biggest.
//!
//! The algorithm is the Chase-Lev deque, with the memory orderings proven correct in "Correct and
//! Efficient Work-Stealing for Weak Memory Models" (Lê, Pop, Cohen and Zappa Nardelli, 2013). Its
//! buffer has a fixed capacity instead of growing, so that no buffer is ever freed while a thief
//! still reads it.

use std::cell::Cell;
use std::marker::PhantomData;
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, AtomicPtr, Ordering, fence};

use super::job::{JobHeader, JobRef};
use crate::padded::CachePadded;

/// The state shared by the owner of a deque and its thieves.
struct Inner {
    /// Index of the oldest job, the next one to steal. Only grows.
    top: CachePadded<AtomicIsize>,
    /// Index one past the newest job, where the owner pushes the next one.
    bottom: CachePadded<AtomicIsize>,
    /// The jobs, at their index modulo the capacity.
    slots: Box<[AtomicPtr<JobHeader>]>,
    /// The capacity minus one: the capacity is a power of two.
    mask: usize,
    /// The number of slots.
    capacity: isize,
}

impl Inner {
    fn slot(&self, index: isize) -> &AtomicPtr<JobHeader> {
        &self.slots[index.cast_unsigned() & self.mask]
    }
}

/// The owner's end of a deque: pushes and pops jobs.
///
/// It is not `Sync` and not `Clone`, so only one thread at a time can push and pop, as the
/// algorithm requires.
pub(crate) struct Deque {
    inner: Arc<Inner>,
    _not_sync: PhantomData<Cell<()>>,
}

/// The thieves' end of a deque: steals jobs. Any number of threads can steal at the same time.
#[derive(Clone)]
pub(crate) struct Stealer {
    inner: Arc<Inner>,
}

/// The outcome of [`Stealer::steal`].
pub(crate) enum Steal {
    /// The deque was empty.
    Empty,
    /// Another thread took the job first: the deque may still hold jobs.
    Retry,
    /// The stolen job.
    Success(JobRef),
}

impl Deque {
    /// Makes a deque that holds up to `capacity` jobs.
    ///
    /// # Panics
    ///
    /// Panics if `capacity` is not a power of two.
    pub(crate) fn new(capacity: usize) -> (Self, Stealer) {
        assert!(
            capacity.is_power_of_two(),
            "the capacity of a deque is a power of two"
        );
        let inner = Arc::new(Inner {
            top: CachePadded(AtomicIsize::new(0)),
            bottom: CachePadded(AtomicIsize::new(0)),
            slots: (0..capacity)
                .map(|_| AtomicPtr::new(ptr::null_mut()))
                .collect(),
            mask: capacity - 1,
            capacity: isize::try_from(capacity).expect("a power of two that fits in memory"),
        });
        let stealer = Stealer {
            inner: Arc::clone(&inner),
        };
        let deque = Self {
            inner,
            _not_sync: PhantomData,
        };
        (deque, stealer)
    }

    /// Pushes a job at the bottom.
    ///
    /// # Errors
    ///
    /// Gives the job back when the deque is full.
    pub(crate) fn push(&self, job: JobRef) -> Result<(), JobRef> {
        let inner = &*self.inner;
        let bottom = inner.bottom.load(Ordering::Relaxed);
        let top = inner.top.load(Ordering::Acquire);
        if bottom - top >= inner.capacity {
            return Err(job);
        }
        inner.slot(bottom).store(job.into_raw(), Ordering::Relaxed);
        // Publishes the job, and the data it points to, to the thieves that read `bottom`.
        fence(Ordering::Release);
        inner.bottom.store(bottom + 1, Ordering::Relaxed);
        Ok(())
    }

    /// Pops the newest job, from the bottom.
    pub(crate) fn pop(&self) -> Option<JobRef> {
        let inner = &*self.inner;
        let bottom = inner.bottom.load(Ordering::Relaxed) - 1;
        inner.bottom.store(bottom, Ordering::Relaxed);
        // Orders the reservation of the bottom job before the read of `top`, against the fence
        // of `steal`: a thief and the owner never both take the same job.
        fence(Ordering::SeqCst);
        let top = inner.top.load(Ordering::Relaxed);
        if top > bottom {
            inner.bottom.store(bottom + 1, Ordering::Relaxed);
            return None;
        }
        let raw = inner.slot(bottom).load(Ordering::Relaxed);
        if top == bottom {
            // The last job: the thieves may take it too, the first to move `top` wins it.
            let won = inner
                .top
                .compare_exchange(top, top + 1, Ordering::SeqCst, Ordering::Relaxed)
                .is_ok();
            inner.bottom.store(bottom + 1, Ordering::Relaxed);
            if !won {
                return None;
            }
        }
        // SAFETY: the slot at `bottom` holds a job pushed by `push` and taken by no one: thieves
        // only take jobs below `bottom`, and the last job goes to whoever moves `top` first,
        // this thread here. So it is turned back into a job once.
        Some(unsafe { JobRef::from_raw(raw) })
    }
}

impl Stealer {
    /// Steals the oldest job, from the top.
    pub(crate) fn steal(&self) -> Steal {
        let inner = &*self.inner;
        let top = inner.top.load(Ordering::Acquire);
        // Orders the read of `top` before the read of `bottom`, against the fence of `pop`.
        fence(Ordering::SeqCst);
        let bottom = inner.bottom.load(Ordering::Acquire);
        if top >= bottom {
            return Steal::Empty;
        }
        // The owner may overwrite this slot as soon as `top` moves past it. The value read is
        // then stale, but the exchange below fails and it is thrown away.
        let raw = inner.slot(top).load(Ordering::Relaxed);
        if inner
            .top
            .compare_exchange(top, top + 1, Ordering::SeqCst, Ordering::Relaxed)
            .is_err()
        {
            return Steal::Retry;
        }
        // SAFETY: the slot at `top` held a job pushed by `push`, published by the acquire load of
        // `bottom`, and this thread moved `top` past it: no other thief and not the owner can
        // take it anymore. So it is turned back into a job once.
        Steal::Success(unsafe { JobRef::from_raw(raw) })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;

    use super::super::job::test_jobs::{assert_each_ran_once, counters, counting_job};
    use super::{Deque, Steal};

    const CAPACITY: usize = 8;
    /// Fewer jobs under Miri, which runs code thousands of times slower.
    const CONTENDED_JOB_COUNT: usize = if cfg!(miri) { 64 } else { 20_000 };
    const THIEF_COUNT: usize = 3;

    #[test]
    fn owner_pops_newest_first_and_thieves_steal_oldest_first() {
        let (deque, stealer) = Deque::new(CAPACITY);
        let counts = counters(3);
        for index in 0..3 {
            assert!(deque.push(counting_job(&counts, index)).is_ok());
        }

        deque.pop().expect("job 2").run();
        assert_eq!(counts[2].load(Ordering::Relaxed), 1);
        let Steal::Success(job) = stealer.steal() else {
            panic!("job 0 was not stolen");
        };
        job.run();
        assert_eq!(counts[0].load(Ordering::Relaxed), 1);
        deque.pop().expect("job 1").run();

        assert!(deque.pop().is_none());
        assert!(matches!(stealer.steal(), Steal::Empty));
        assert_each_ran_once(&counts);
    }

    #[test]
    fn full_deque_gives_the_job_back() {
        let (deque, _stealer) = Deque::new(CAPACITY);
        let counts = counters(CAPACITY + 1);
        for index in 0..CAPACITY {
            assert!(deque.push(counting_job(&counts, index)).is_ok());
        }

        let rejected = deque
            .push(counting_job(&counts, CAPACITY))
            .expect_err("the deque is full");
        rejected.run();
        while let Some(job) = deque.pop() {
            job.run();
        }
        assert_each_ran_once(&counts);
    }

    #[test]
    fn slots_are_reused_after_wrapping_around() {
        let (deque, stealer) = Deque::new(CAPACITY);
        let counts = counters(CAPACITY * 4);
        for index in 0..CAPACITY * 4 {
            assert!(deque.push(counting_job(&counts, index)).is_ok());
            let Steal::Success(job) = stealer.steal() else {
                panic!("job {index} was not stolen");
            };
            job.run();
        }
        assert_each_ran_once(&counts);
    }

    #[test]
    fn every_job_runs_once_under_contention() {
        let (deque, stealer) = Deque::new(CAPACITY);
        let counts = counters(CONTENDED_JOB_COUNT);
        let owner_done = AtomicBool::new(false);

        thread::scope(|scope| {
            for _ in 0..THIEF_COUNT {
                scope.spawn(|| {
                    loop {
                        // Reads the flag before stealing, so that a deque found empty after it
                        // is set stays empty.
                        let done = owner_done.load(Ordering::Acquire);
                        match stealer.steal() {
                            Steal::Success(job) => job.run(),
                            Steal::Retry => {}
                            Steal::Empty if done => break,
                            Steal::Empty => thread::yield_now(),
                        }
                    }
                });
            }

            for index in 0..CONTENDED_JOB_COUNT {
                let mut job = counting_job(&counts, index);
                while let Err(rejected) = deque.push(job) {
                    job = rejected;
                    if let Some(popped) = deque.pop() {
                        popped.run();
                    }
                }
                // Pops some jobs too, to race the thieves for the last job of the deque.
                if index % 2 == 0
                    && let Some(popped) = deque.pop()
                {
                    popped.run();
                }
            }
            while let Some(job) = deque.pop() {
                job.run();
            }
            owner_done.store(true, Ordering::Release);
        });

        assert_each_ran_once(&counts);
    }
}
