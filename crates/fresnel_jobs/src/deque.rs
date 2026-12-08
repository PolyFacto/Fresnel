//! Lock-free work-stealing deque (Chase-Lev), one per worker.
//!
//! The owning worker pushes and pops jobs at the bottom, in LIFO order: the job it just created is the one
//! whose data is still in its cache. Other workers steal from the top, in FIFO order: the oldest jobs are the
//! biggest ones in a recursive split. Owner operations need no synchronization with thieves except when one
//! job is left; thieves race on a single compare-and-swap.
//!
//! Memory orderings follow N. M. Lê, A. Pop, A. Cohen, F. Zappa Nardelli, *Correct and Efficient
//! Work-Stealing for Weak Memory Models* (PPoPP 2013), proven correct for the C11 memory model.
//!
//! When the buffer is full, the owner replaces it by one twice as large. A thief may still be reading the old
//! one, so it is not freed: the new buffer keeps it alive, and the whole chain is freed with the deque. The
//! memory kept that way is less than the current buffer's.

use std::marker::PhantomData;
use std::ptr;

use crate::job::{JobHeader, JobRef};
use crate::sync::{Arc, AtomicIsize, AtomicPtr, Ordering, fence};

/// Slots of a new deque. A power of two; enough for the jobs a worker queues in a typical recursive split, so
/// that buffers rarely grow.
const INITIAL_CAPACITY: usize = 256;

/// Creates an empty deque, as its owner's handle and a handle for thieves.
pub(crate) fn new() -> (Worker, Stealer) {
    let inner = Arc::new(Inner {
        top: AtomicIsize::new(0),
        bottom: AtomicIsize::new(0),
        buffer: AtomicPtr::new(Buffer::allocate(INITIAL_CAPACITY, ptr::null_mut())),
    });
    let stealer = Stealer {
        inner: Arc::clone(&inner),
    };
    let worker = Worker {
        inner,
        _not_sync: PhantomData,
    };
    (worker, stealer)
}

/// Outcome of a steal attempt.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Steal {
    /// The deque was empty.
    Empty,
    /// Another thread took the job first: the deque may still hold jobs.
    Retry,
    /// The oldest job of the deque.
    Success(JobRef),
}

/// The owner's handle: pushes and pops. Exactly one exists per deque, and it is not `Sync`, so only one
/// thread at a time can use it.
#[derive(Debug)]
pub(crate) struct Worker {
    inner: Arc<Inner>,
    /// Owner operations assume no other thread runs them concurrently.
    _not_sync: PhantomData<std::cell::Cell<()>>,
}

impl Worker {
    /// Adds a job at the bottom.
    pub(crate) fn push(&self, job: JobRef) {
        let inner = &*self.inner;
        let bottom = inner.bottom.load(Ordering::Relaxed);
        let top = inner.top.load(Ordering::Acquire);
        let mut buffer = inner.buffer.load(Ordering::Relaxed);
        // SAFETY: only the owner replaces the buffer, and every buffer lives as long as the deque.
        let capacity = unsafe { (*buffer).capacity() };
        if bottom - top >= isize_from(capacity) {
            buffer = self.grow(buffer, top, bottom);
        }
        // SAFETY: as above; `buffer` is current.
        unsafe { (*buffer).slot(bottom) }.store(job.as_ptr(), Ordering::Relaxed);
        // Publishes the slot before the new bottom that makes it visible to thieves.
        fence(Ordering::Release);
        inner.bottom.store(bottom + 1, Ordering::Relaxed);
    }

    /// Takes the job at the bottom (the most recently pushed), if any.
    pub(crate) fn pop(&self) -> Option<JobRef> {
        let inner = &*self.inner;
        let bottom = inner.bottom.load(Ordering::Relaxed) - 1;
        let buffer = inner.buffer.load(Ordering::Relaxed);
        inner.bottom.store(bottom, Ordering::Relaxed);
        // Orders the reservation of the bottom slot before reading `top`, against the same fence in `steal`.
        fence(Ordering::SeqCst);
        let top = inner.top.load(Ordering::Relaxed);
        if top > bottom {
            inner.bottom.store(bottom + 1, Ordering::Relaxed);
            return None;
        }
        // SAFETY: only the owner replaces the buffer, and every buffer lives as long as the deque.
        let pointer = unsafe { (*buffer).slot(bottom) }.load(Ordering::Relaxed);
        if top == bottom {
            // Last job: thieves may be taking it at the same time; whoever advances `top` owns it.
            let is_won = inner
                .top
                .compare_exchange(top, top + 1, Ordering::SeqCst, Ordering::Relaxed)
                .is_ok();
            inner.bottom.store(bottom + 1, Ordering::Relaxed);
            if !is_won {
                return None;
            }
        }
        // SAFETY: slots between `top` and `bottom` hold pushed jobs, and this one is now owned by the caller.
        unsafe { JobRef::from_ptr(pointer) }
    }

    /// Replaces a full buffer with one twice as large holding the same jobs, and returns it.
    #[cold]
    fn grow(&self, old: *mut Buffer, top: isize, bottom: isize) -> *mut Buffer {
        // SAFETY: `old` is the current buffer; only the owner (this thread) replaces it.
        let old_buffer = unsafe { &*old };
        let new_capacity = old_buffer.capacity() * 2;
        // The new buffer takes ownership of the old one, which stays alive until the deque is dropped. It is
        // kept as a raw pointer: rebuilding a `Box` would claim exclusive access while thieves may read it.
        let new = Buffer::allocate(new_capacity, old);
        // SAFETY: `new` was just allocated and is not shared yet.
        let new_buffer = unsafe { &*new };
        for index in top..bottom {
            let job = old_buffer.slot(index).load(Ordering::Relaxed);
            new_buffer.slot(index).store(job, Ordering::Relaxed);
        }
        // Thieves that load the new buffer (with `Acquire`) see the copied slots.
        self.inner.buffer.store(new, Ordering::Release);
        new
    }
}

/// A thief's handle. Any number of threads may steal concurrently.
#[derive(Clone, Debug)]
pub(crate) struct Stealer {
    inner: Arc<Inner>,
}

impl Stealer {
    /// Tries to take the job at the top (the oldest).
    pub(crate) fn steal(&self) -> Steal {
        let inner = &*self.inner;
        let top = inner.top.load(Ordering::Acquire);
        // Orders reading `top` before reading `bottom`, against the same fence in `pop`.
        fence(Ordering::SeqCst);
        let bottom = inner.bottom.load(Ordering::Acquire);
        if top >= bottom {
            return Steal::Empty;
        }
        let buffer = inner.buffer.load(Ordering::Acquire);
        // SAFETY: buffers live as long as the deque, which this handle keeps alive. While `top` has not moved,
        // the owner cannot have overwritten this slot: it grows the buffer instead of wrapping onto `top`.
        let pointer = unsafe { (*buffer).slot(top) }.load(Ordering::Relaxed);
        if inner
            .top
            .compare_exchange(top, top + 1, Ordering::SeqCst, Ordering::Relaxed)
            .is_err()
        {
            return Steal::Retry;
        }
        // SAFETY: the slot held a pushed job (top < bottom), now owned by this thief.
        match unsafe { JobRef::from_ptr(pointer) } {
            Some(job) => Steal::Success(job),
            None => unreachable!("a slot between top and bottom always holds a job"),
        }
    }
}

/// State shared by the owner and the thieves.
#[derive(Debug)]
struct Inner {
    /// Index of the oldest job; only increases, through compare-and-swap.
    top: AtomicIsize,
    /// Index one past the newest job; only written by the owner.
    bottom: AtomicIsize,
    /// Current ring buffer, from `Buffer::allocate`.
    buffer: AtomicPtr<Buffer>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        let buffer = self.buffer.load(Ordering::Relaxed);
        // SAFETY: the deque owns its current buffer (and, through it, every previous one); no handle is left.
        drop(unsafe { Box::from_raw(buffer) });
    }
}

/// Ring buffer of job slots.
#[derive(Debug)]
struct Buffer {
    /// `capacity` slots, a power of two, indexed modulo the capacity.
    slots: Box<[AtomicPtr<JobHeader>]>,
    /// The buffer this one replaced (from `Buffer::allocate`, owned by this one), or null: kept alive for
    /// thieves that may still read it.
    previous: *mut Buffer,
}

impl Buffer {
    /// Allocates a buffer of `capacity` empty slots (a power of two), taking ownership of `previous` (null or
    /// from `Buffer::allocate`), and returns its owning pointer.
    fn allocate(capacity: usize, previous: *mut Self) -> *mut Self {
        debug_assert!(capacity.is_power_of_two(), "the slot index is a mask");
        let slots = (0..capacity)
            .map(|_| AtomicPtr::new(ptr::null_mut()))
            .collect();
        Box::into_raw(Box::new(Self { slots, previous }))
    }

    fn capacity(&self) -> usize {
        self.slots.len()
    }

    /// The slot for logical position `index`.
    fn slot(&self, index: isize) -> &AtomicPtr<JobHeader> {
        // Positions are never negative when a slot is accessed; the cast keeps the low bits either way.
        let position = index as usize & (self.capacity() - 1);
        &self.slots[position]
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        if !self.previous.is_null() {
            // SAFETY: `previous` came from `Buffer::allocate` and is owned by this buffer, which is being dropped
            // with the deque: no thief can read it anymore.
            drop(unsafe { Box::from_raw(self.previous) });
        }
    }
}

/// A buffer capacity as a deque position difference.
fn isize_from(capacity: usize) -> isize {
    isize::try_from(capacity).expect("a buffer capacity fits in memory, hence in an isize")
}

#[cfg(all(test, not(loom)))]
mod tests {
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicBool, Ordering as StdOrdering};
    use std::thread;

    use super::*;
    use crate::job::test_support::{headers, job_ref};

    /// Jobs pushed by the concurrent tests: enough to grow the buffer several times. Smaller under Miri, which
    /// is much slower.
    const CONCURRENT_JOB_COUNT: usize = if cfg!(miri) { 300 } else { 20_000 };
    /// Thieves in the concurrent tests.
    const THIEF_COUNT: usize = 3;

    #[test]
    fn owner_pops_in_lifo_order() {
        let jobs = headers(3);
        let (worker, _stealer) = new();
        for header in &*jobs {
            worker.push(job_ref(header));
        }
        for header in jobs.iter().rev() {
            assert_eq!(worker.pop(), Some(job_ref(header)));
        }
        assert_eq!(worker.pop(), None);
    }

    #[test]
    fn thieves_steal_in_fifo_order() {
        let jobs = headers(3);
        let (worker, stealer) = new();
        for header in &*jobs {
            worker.push(job_ref(header));
        }
        for header in &*jobs {
            assert_eq!(stealer.steal(), Steal::Success(job_ref(header)));
        }
        assert_eq!(stealer.steal(), Steal::Empty);
    }

    #[test]
    fn growing_keeps_every_job() {
        let jobs = headers(INITIAL_CAPACITY * 4 + 1);
        let (worker, stealer) = new();
        for header in &*jobs {
            worker.push(job_ref(header));
        }
        assert_eq!(stealer.steal(), Steal::Success(job_ref(&jobs[0])));
        for header in jobs[1..].iter().rev() {
            assert_eq!(worker.pop(), Some(job_ref(header)));
        }
        assert_eq!(worker.pop(), None);
    }

    /// Every job pushed is taken exactly once, by the owner or by a thief, while the buffer grows.
    #[test]
    fn concurrent_owner_and_thieves_take_each_job_once() {
        let jobs = headers(CONCURRENT_JOB_COUNT);
        let (worker, stealer) = new();
        let is_pushing_done = AtomicBool::new(false);
        let mut taken: Vec<JobRef> = Vec::new();
        thread::scope(|scope| {
            let thieves: Vec<_> = (0..THIEF_COUNT)
                .map(|_| {
                    let stealer = stealer.clone();
                    let is_pushing_done = &is_pushing_done;
                    scope.spawn(move || steal_until_done(&stealer, is_pushing_done))
                })
                .collect();
            for (index, header) in jobs.iter().enumerate() {
                worker.push(job_ref(header));
                // Pop now and then so that the owner and the thieves race for the last jobs.
                if index % 3 == 0 {
                    taken.extend(worker.pop());
                }
            }
            is_pushing_done.store(true, StdOrdering::SeqCst);
            while let Some(job) = worker.pop() {
                taken.push(job);
            }
            for thief in thieves {
                taken.extend(thief.join().expect("thieves do not panic"));
            }
        });
        let unique: HashSet<_> = taken.iter().map(|job| job.as_ptr()).collect();
        assert_eq!(taken.len(), CONCURRENT_JOB_COUNT, "no job lost");
        assert_eq!(unique.len(), CONCURRENT_JOB_COUNT, "no job taken twice");
    }

    /// Steals until the deque is empty after the owner has pushed every job; returns the jobs stolen.
    fn steal_until_done(stealer: &Stealer, is_pushing_done: &AtomicBool) -> Vec<JobRef> {
        let mut stolen = Vec::new();
        loop {
            match stealer.steal() {
                Steal::Success(job) => stolen.push(job),
                Steal::Retry => {}
                Steal::Empty if is_pushing_done.load(StdOrdering::SeqCst) => return stolen,
                Steal::Empty => thread::yield_now(),
            }
        }
    }
}

#[cfg(all(test, loom))]
mod loom_tests {
    use super::*;
    use crate::job::test_support::{headers, job_ref};

    /// The owner pushes two jobs and pops while a thief steals: each job is taken exactly once.
    #[test]
    fn pop_and_steal_take_each_job_once() {
        loom::model(|| {
            let jobs = headers(2);
            let first = job_ref(&jobs[0]);
            let second = job_ref(&jobs[1]);
            let (worker, stealer) = new();
            worker.push(first);
            worker.push(second);
            let thief = loom::thread::spawn(move || match stealer.steal() {
                Steal::Success(job) => Some(job.as_ptr() as usize),
                Steal::Empty | Steal::Retry => None,
            });
            let mut taken: Vec<usize> = Vec::new();
            while let Some(job) = worker.pop() {
                taken.push(job.as_ptr() as usize);
            }
            taken.extend(thief.join().expect("the thief does not panic"));
            taken.sort_unstable();
            let mut expected = vec![first.as_ptr() as usize, second.as_ptr() as usize];
            expected.sort_unstable();
            assert_eq!(taken, expected);
        });
    }

    /// Two thieves race for the last job against the owner: exactly one gets it.
    #[test]
    fn last_job_goes_to_exactly_one_thread() {
        loom::model(|| {
            let jobs = headers(1);
            let job = job_ref(&jobs[0]);
            let (worker, stealer) = new();
            worker.push(job);
            let thieves: Vec<_> = (0..2)
                .map(|_| {
                    let stealer = stealer.clone();
                    loom::thread::spawn(move || matches!(stealer.steal(), Steal::Success(_)))
                })
                .collect();
            let mut winners = usize::from(worker.pop().is_some());
            for thief in thieves {
                winners += usize::from(thief.join().expect("thieves do not panic"));
            }
            assert_eq!(winners, 1);
        });
    }
}
