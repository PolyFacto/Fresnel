//! State shared by the workers of one pool: their deques, the injector, sleep and termination.

use std::panic;
use std::ptr;
use std::sync::Arc;

use crate::deque::{self, Stealer};
use crate::detached::DetachedJobs;
use crate::injector::Injector;
use crate::job::JobRef;
use crate::latch::Latch;
use crate::sleep::Sleep;
use crate::stack_job::StackJob;
use crate::worker::WorkerThread;

#[derive(Debug)]
pub(crate) struct Registry {
    /// Thieves' handles to each worker's deque, by worker index.
    stealers: Box<[Stealer]>,
    injector: Injector,
    sleep: Sleep,
    /// Set when the pool shuts down; worker `index` returns once its latch is set.
    terminate: Box<[Latch]>,
    /// Detached jobs not finished yet, which the pool waits for before setting `terminate`.
    detached: DetachedJobs,
}

impl Registry {
    /// A registry for `worker_count` workers, and the owner handles of their deques, by worker index.
    pub(crate) fn new(worker_count: usize) -> (Arc<Self>, Vec<deque::Worker>) {
        let (deques, stealers): (Vec<_>, Vec<_>) = (0..worker_count).map(|_| deque::new()).unzip();
        let registry = Self {
            stealers: stealers.into_boxed_slice(),
            injector: Injector::new(),
            sleep: Sleep::new(worker_count),
            terminate: (0..worker_count).map(Latch::for_worker).collect(),
            detached: DetachedJobs::new(),
        };
        (Arc::new(registry), deques)
    }

    pub(crate) fn worker_count(&self) -> usize {
        self.stealers.len()
    }

    pub(crate) fn stealers(&self) -> &[Stealer] {
        &self.stealers
    }

    pub(crate) const fn sleep(&self) -> &Sleep {
        &self.sleep
    }

    pub(crate) fn terminate_latch(&self, index: usize) -> &Latch {
        &self.terminate[index]
    }

    pub(crate) const fn detached(&self) -> &DetachedJobs {
        &self.detached
    }

    /// Queues `job` on the calling worker's deque if it is one of this pool's, or hands it to the pool from
    /// outside otherwise.
    pub(crate) fn submit(&self, job: JobRef) {
        WorkerThread::with_current(|current| match current {
            Some(worker) if ptr::eq(worker.registry(), self) => worker.push(job),
            _ => self.inject(job),
        });
    }

    /// Hands `job` to the pool from a thread outside it.
    pub(crate) fn inject(&self, job: JobRef) {
        self.injector.push(job);
        // Workers are mostly all asleep when external work arrives: which one wakes does not matter.
        self.sleep.wake_one(0);
    }

    /// Takes a job submitted from outside the pool, if any; `start` spreads workers over the injector's slots.
    pub(crate) fn pop_injected(&self, start: usize) -> Option<JobRef> {
        self.injector.pop(start)
    }

    /// Waits for the detached jobs, then makes every worker return once it runs out of work. Called once, when
    /// the pool is dropped.
    pub(crate) fn terminate(&self) {
        self.detached.wait_all();
        for latch in &*self.terminate {
            // SAFETY: the registry owns its termination latches and outlives this call; each is set once.
            unsafe { Latch::set(latch, &self.sleep) };
        }
    }

    /// Runs `op` on a worker of this pool and returns its result. On one of its workers, `op` runs right away;
    /// on any other thread, it is handed to the pool and the thread blocks until it is done.
    ///
    /// A panic in `op` is resumed on the calling thread.
    pub(crate) fn in_worker<OP, R>(&self, op: OP) -> R
    where
        OP: FnOnce(&WorkerThread) -> R + Send,
        R: Send,
    {
        WorkerThread::with_current(|current| match current {
            Some(worker) if ptr::eq(worker.registry(), self) => op(worker),
            _ => self.in_worker_blocking(op),
        })
    }

    fn in_worker_blocking<OP, R>(&self, op: OP) -> R
    where
        OP: FnOnce(&WorkerThread) -> R + Send,
        R: Send,
    {
        let job = StackJob::new(op, Latch::for_current_thread());
        // SAFETY: `job` stays in this frame until its latch is set, below.
        self.inject(unsafe { job.as_job_ref() });
        job.latch().wait_blocking();
        job.into_result()
            .unwrap_or_else(|payload| panic::resume_unwind(payload))
    }
}
