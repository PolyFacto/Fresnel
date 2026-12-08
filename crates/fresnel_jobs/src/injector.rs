//! Lock-free queue of jobs submitted from threads outside the pool.
//!
//! A thread that is not a worker (the main thread, an I/O thread) hands its work to the pool here, then blocks
//! until it is done. The queue is a fixed array of slots, each empty or holding one job: pushing is one
//! compare-and-swap into an empty slot, popping one swap out of a full slot. With one root job per blocked
//! external thread, the queue holds a handful of jobs at most, so scanning the slots is cheap, and a counter
//! lets idle workers skip the scan entirely when it is empty.

use std::ptr;

use crate::job::{JobHeader, JobRef};
use crate::sync::{AtomicPtr, AtomicUsize, Ordering, yield_now};

/// Jobs the queue can hold at once: far more than the external threads that may wait on the pool together.
const SLOT_COUNT: usize = 64;

#[derive(Debug)]
pub(crate) struct Injector {
    /// Each slot is null or holds a job.
    slots: Box<[AtomicPtr<JobHeader>]>,
    /// Jobs pushed and not yet popped, counted before they are stored: zero means there is nothing to scan.
    len: AtomicUsize,
}

impl Injector {
    pub(crate) fn new() -> Self {
        Self {
            slots: (0..SLOT_COUNT)
                .map(|_| AtomicPtr::new(ptr::null_mut()))
                .collect(),
            len: AtomicUsize::new(0),
        }
    }

    /// Stores `job` in a free slot. If every slot is taken (more than [`SLOT_COUNT`] external threads waiting
    /// at once), yields until a worker frees one.
    pub(crate) fn push(&self, job: JobRef) {
        self.len.fetch_add(1, Ordering::SeqCst);
        loop {
            for slot in &*self.slots {
                if slot
                    .compare_exchange(
                        ptr::null_mut(),
                        job.as_ptr(),
                        Ordering::Release,
                        Ordering::Relaxed,
                    )
                    .is_ok()
                {
                    return;
                }
            }
            yield_now();
        }
    }

    /// Takes a job, scanning from slot `start` (any value: it is wrapped) so that workers spread over the
    /// slots and no slot is always scanned last.
    pub(crate) fn pop(&self, start: usize) -> Option<JobRef> {
        if self.len.load(Ordering::Relaxed) == 0 {
            return None;
        }
        let slot_count = self.slots.len();
        for offset in 0..slot_count {
            let slot = &self.slots[(start.wrapping_add(offset)) % slot_count];
            if slot.load(Ordering::Relaxed).is_null() {
                continue;
            }
            let pointer = slot.swap(ptr::null_mut(), Ordering::Acquire);
            // SAFETY: non-null slots hold jobs pushed and not yet executed; the swap made this one ours.
            if let Some(job) = unsafe { JobRef::from_ptr(pointer) } {
                self.len.fetch_sub(1, Ordering::Relaxed);
                return Some(job);
            }
        }
        None
    }
}

#[cfg(all(test, not(loom)))]
mod tests {
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicBool, Ordering as StdOrdering};
    use std::thread;

    use super::*;
    use crate::job::test_support::{headers, job_ref};

    /// Jobs pushed by each producer in the concurrent test; smaller under Miri, which is much slower.
    const JOBS_PER_PRODUCER: usize = if cfg!(miri) { 50 } else { 5_000 };
    /// Producer and consumer threads in the concurrent test.
    const THREADS_PER_SIDE: usize = 3;

    #[test]
    fn empty_queue_pops_nothing() {
        assert_eq!(Injector::new().pop(0), None);
    }

    #[test]
    fn pop_scans_from_any_start() {
        let jobs = headers(1);
        let injector = Injector::new();
        injector.push(job_ref(&jobs[0]));
        assert_eq!(injector.pop(SLOT_COUNT * 3 + 5), Some(job_ref(&jobs[0])));
        assert_eq!(injector.pop(0), None);
    }

    /// With more jobs in flight than slots, producers wait for free slots and no job is lost or duplicated.
    #[test]
    fn concurrent_producers_and_consumers_move_each_job_once() {
        let jobs = headers(JOBS_PER_PRODUCER * THREADS_PER_SIDE);
        let injector = Injector::new();
        let is_producing_done = AtomicBool::new(false);
        let mut taken = Vec::new();
        thread::scope(|scope| {
            let consumers: Vec<_> = (0..THREADS_PER_SIDE)
                .map(|consumer| {
                    let (injector, is_producing_done) = (&injector, &is_producing_done);
                    scope.spawn(move || {
                        let mut popped = Vec::new();
                        loop {
                            match injector.pop(consumer) {
                                Some(job) => popped.push(job),
                                None if is_producing_done.load(StdOrdering::SeqCst) => {
                                    return popped;
                                }
                                None => thread::yield_now(),
                            }
                        }
                    })
                })
                .collect();
            let producers: Vec<_> = jobs
                .chunks(JOBS_PER_PRODUCER)
                .map(|chunk| {
                    let injector = &injector;
                    scope.spawn(move || chunk.iter().for_each(|job| injector.push(job_ref(job))))
                })
                .collect();
            for producer in producers {
                producer.join().expect("producers do not panic");
            }
            is_producing_done.store(true, StdOrdering::SeqCst);
            for consumer in consumers {
                taken.extend(consumer.join().expect("consumers do not panic"));
            }
        });
        let unique: HashSet<_> = taken.iter().map(|job| job.as_ptr()).collect();
        assert_eq!(taken.len(), jobs.len(), "no job lost");
        assert_eq!(unique.len(), jobs.len(), "no job taken twice");
    }
}

#[cfg(all(test, loom))]
mod loom_tests {
    use super::*;
    use crate::job::test_support::{headers, job_ref};
    use crate::sync::Arc;

    /// Two producers and a consumer: both jobs come out exactly once.
    #[test]
    fn each_pushed_job_is_popped_once() {
        loom::model(|| {
            let jobs = headers(2);
            let pointers: Vec<usize> = jobs
                .iter()
                .map(|job| job_ref(job).as_ptr() as usize)
                .collect();
            let injector = Arc::new(Injector::new());
            let producers: Vec<_> = pointers
                .iter()
                .map(|&pointer| {
                    let injector = Arc::clone(&injector);
                    loom::thread::spawn(move || {
                        // SAFETY: the pointer comes from `job_ref` and the job is never executed.
                        let job = unsafe { JobRef::from_ptr(pointer as *mut JobHeader) };
                        injector.push(job.expect("test jobs are not null"));
                    })
                })
                .collect();
            let mut popped = Vec::new();
            popped.extend(injector.pop(0).map(|job| job.as_ptr() as usize));
            for producer in producers {
                producer.join().expect("producers do not panic");
            }
            while let Some(job) = injector.pop(1) {
                popped.push(job.as_ptr() as usize);
            }
            popped.sort_unstable();
            let mut expected = pointers.clone();
            expected.sort_unstable();
            assert_eq!(popped, expected);
        });
    }
}
