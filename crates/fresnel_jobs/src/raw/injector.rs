//! Injector: the queue of the jobs spawned by threads that are not workers, such as the main
//! thread. Any number of threads push and pop at the same time.
//!
//! The algorithm is the bounded multi-producer multi-consumer queue of Dmitry Vyukov: each slot
//! carries a sequence number that says whether it is ready to be written or to be read, so that
//! producers and consumers only contend on the slot they target.

use std::cmp;
use std::ptr;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

use super::job::{JobHeader, JobRef};
use crate::padded::CachePadded;

/// A slot of the queue.
struct Slot {
    /// Equal to the position of the next write when the slot is free, and to that position plus
    /// one once the job is written.
    sequence: AtomicUsize,
    job: AtomicPtr<JobHeader>,
}

/// A bounded, lock-free queue of jobs, first in first out.
pub(crate) struct Injector {
    /// Position of the next job to pop.
    head: CachePadded<AtomicUsize>,
    /// Position of the next job to push.
    tail: CachePadded<AtomicUsize>,
    /// The jobs, at their position modulo the capacity.
    slots: Box<[Slot]>,
    /// The capacity minus one: the capacity is a power of two.
    mask: usize,
}

impl Injector {
    /// Makes a queue that holds up to `capacity` jobs.
    ///
    /// # Panics
    ///
    /// Panics if `capacity` is not a power of two.
    pub(crate) fn new(capacity: usize) -> Self {
        assert!(
            capacity.is_power_of_two(),
            "the capacity of an injector is a power of two"
        );
        Self {
            head: CachePadded(AtomicUsize::new(0)),
            tail: CachePadded(AtomicUsize::new(0)),
            slots: (0..capacity)
                .map(|position| Slot {
                    sequence: AtomicUsize::new(position),
                    job: AtomicPtr::new(ptr::null_mut()),
                })
                .collect(),
            mask: capacity - 1,
        }
    }

    /// Pushes a job at the back.
    ///
    /// # Errors
    ///
    /// Gives the job back when the queue is full.
    pub(crate) fn push(&self, job: JobRef) -> Result<(), JobRef> {
        let mut tail = self.tail.load(Ordering::Relaxed);
        loop {
            let slot = &self.slots[tail & self.mask];
            let sequence = slot.sequence.load(Ordering::Acquire);
            let lag = sequence.wrapping_sub(tail).cast_signed();
            match lag.cmp(&0) {
                cmp::Ordering::Equal => {
                    // The slot is free: the first producer to move `tail` past it writes it.
                    match self.tail.compare_exchange_weak(
                        tail,
                        tail.wrapping_add(1),
                        Ordering::Relaxed,
                        Ordering::Relaxed,
                    ) {
                        Ok(_) => {
                            slot.job.store(job.into_raw(), Ordering::Relaxed);
                            // Publishes the job, and the data it points to, to the consumer.
                            slot.sequence.store(tail.wrapping_add(1), Ordering::Release);
                            return Ok(());
                        }
                        Err(current) => tail = current,
                    }
                }
                cmp::Ordering::Less => {
                    // The slot still holds the job written one lap ago.
                    return Err(job);
                }
                cmp::Ordering::Greater => {
                    // Another producer wrote this slot already.
                    tail = self.tail.load(Ordering::Relaxed);
                }
            }
        }
    }

    /// Pops the oldest job, from the front.
    pub(crate) fn pop(&self) -> Option<JobRef> {
        let mut head = self.head.load(Ordering::Relaxed);
        loop {
            let slot = &self.slots[head & self.mask];
            let sequence = slot.sequence.load(Ordering::Acquire);
            let lag = sequence.wrapping_sub(head.wrapping_add(1)).cast_signed();
            match lag.cmp(&0) {
                cmp::Ordering::Equal => {
                    // The slot holds a job: the first consumer to move `head` past it takes it.
                    match self.head.compare_exchange_weak(
                        head,
                        head.wrapping_add(1),
                        Ordering::Relaxed,
                        Ordering::Relaxed,
                    ) {
                        Ok(_) => {
                            let raw = slot.job.load(Ordering::Relaxed);
                            // Frees the slot for the producer of the next lap.
                            slot.sequence
                                .store(head.wrapping_add(self.slots.len()), Ordering::Release);
                            // SAFETY: the slot held a job pushed by `push`, published by the
                            // acquire load of its sequence, and this thread moved `head` past
                            // it: no other consumer can take it. So it is turned back into a
                            // job once.
                            return Some(unsafe { JobRef::from_raw(raw) });
                        }
                        Err(current) => head = current,
                    }
                }
                cmp::Ordering::Less => {
                    // The slot has not been written yet: the queue is empty.
                    return None;
                }
                cmp::Ordering::Greater => {
                    // Another consumer took this slot already.
                    head = self.head.load(Ordering::Relaxed);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;

    use super::super::job::test_jobs::{assert_each_ran_once, counters, counting_job};
    use super::Injector;

    const CAPACITY: usize = 8;
    /// Fewer jobs under Miri, which runs code thousands of times slower.
    const JOBS_PER_PRODUCER: usize = if cfg!(miri) { 16 } else { 5_000 };
    const PRODUCER_COUNT: usize = 3;
    const CONSUMER_COUNT: usize = 3;

    #[test]
    fn pops_oldest_first() {
        let injector = Injector::new(CAPACITY);
        let counts = counters(2);
        assert!(injector.push(counting_job(&counts, 0)).is_ok());
        assert!(injector.push(counting_job(&counts, 1)).is_ok());

        injector.pop().expect("job 0").run();
        assert_eq!(counts[0].load(Ordering::Relaxed), 1);
        assert_eq!(counts[1].load(Ordering::Relaxed), 0);
        injector.pop().expect("job 1").run();
        assert!(injector.pop().is_none());
        assert_each_ran_once(&counts);
    }

    #[test]
    fn full_injector_gives_the_job_back() {
        let injector = Injector::new(CAPACITY);
        let counts = counters(CAPACITY + 1);
        for index in 0..CAPACITY {
            assert!(injector.push(counting_job(&counts, index)).is_ok());
        }

        let rejected = injector
            .push(counting_job(&counts, CAPACITY))
            .expect_err("the injector is full");
        rejected.run();
        while let Some(job) = injector.pop() {
            job.run();
        }
        assert_each_ran_once(&counts);
    }

    #[test]
    fn every_job_runs_once_under_contention() {
        let injector = Injector::new(CAPACITY);
        let counts = counters(PRODUCER_COUNT * JOBS_PER_PRODUCER);
        let ran = AtomicUsize::new(0);

        thread::scope(|scope| {
            for producer in 0..PRODUCER_COUNT {
                let (injector, counts) = (&injector, &counts);
                scope.spawn(move || {
                    for offset in 0..JOBS_PER_PRODUCER {
                        let mut job = counting_job(counts, producer * JOBS_PER_PRODUCER + offset);
                        while let Err(rejected) = injector.push(job) {
                            job = rejected;
                            thread::yield_now();
                        }
                    }
                });
            }
            for _ in 0..CONSUMER_COUNT {
                scope.spawn(|| {
                    while ran.load(Ordering::Relaxed) < PRODUCER_COUNT * JOBS_PER_PRODUCER {
                        if let Some(job) = injector.pop() {
                            job.run();
                            ran.fetch_add(1, Ordering::Relaxed);
                        } else {
                            thread::yield_now();
                        }
                    }
                });
            }
        });

        assert_each_ran_once(&counts);
    }
}
