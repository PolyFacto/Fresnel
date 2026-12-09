//! Detached jobs: work handed to the pool that runs in the background, waited for by nobody.

use std::panic::{self, AssertUnwindSafe};

use crate::heap_job::HeapJob;
use crate::job_system::JobSystem;
use crate::sync::{AtomicUsize, Ordering, yield_now};
use crate::worker::WorkerThread;

impl JobSystem {
    /// Queues `job` to run on the pool in the background, and returns at once: unlike every other operation,
    /// nobody waits for it, so it may only own its data (`'static`). It reports its result through what it
    /// owns, such as a channel.
    ///
    /// Use it for work that outlives a frame, such as loading an asset. A panic in `job` is logged (by the
    /// panic hook of `fresnel_core`'s logging) and goes no further: there is nobody to resume it on. Dropping
    /// the pool waits for every detached job to finish.
    ///
    /// Each job is one heap allocation. From a thread outside the pool, at most 64 jobs wait to be taken by a
    /// worker; beyond, the call yields until a worker takes one: callers spawning many jobs from the main
    /// thread should keep only a few in flight.
    ///
    /// ```
    /// use std::sync::mpsc;
    ///
    /// let jobs = fresnel_jobs::JobSystem::new()?;
    /// let (sender, receiver) = mpsc::channel();
    /// jobs.spawn(move || {
    ///     let _ = sender.send(6 * 7);
    /// });
    /// assert_eq!(receiver.recv(), Ok(42));
    /// # Ok::<(), fresnel_jobs::Error>(())
    /// ```
    pub fn spawn<F>(&self, job: F)
    where
        F: FnOnce() + Send + 'static,
    {
        self.registry().detached().start();
        let wrapper = move |worker: &WorkerThread| {
            if panic::catch_unwind(AssertUnwindSafe(job)).is_err() {
                fresnel_core::error!("a detached job panicked: its work is lost");
            }
            worker.registry().detached().finish();
        };
        // SAFETY: the job borrows nothing (`'static`). The registry submits it to a queue, which hands it to
        // exactly one worker, and the workers keep running until every detached job has finished (the pool
        // waits for them before stopping its workers).
        let job_ref = unsafe { HeapJob::into_job_ref(wrapper) };
        self.registry().submit(job_ref);
    }
}

/// Counts the detached jobs of a pool not finished yet, so that the pool waits for them before it stops.
#[derive(Debug)]
pub(crate) struct DetachedJobs {
    pending: AtomicUsize,
}

impl DetachedJobs {
    pub(crate) fn new() -> Self {
        Self {
            pending: AtomicUsize::new(0),
        }
    }

    /// Counts a job about to be queued.
    fn start(&self) {
        self.pending.fetch_add(1, Ordering::Relaxed);
    }

    /// Counts a job that has finished; what it wrote is visible to whoever then sees the count at zero.
    fn finish(&self) {
        self.pending.fetch_sub(1, Ordering::Release);
    }

    /// Yields the calling thread until every detached job has finished. Called once, when the pool is dropped:
    /// detached jobs are rare and mostly done by then, so yielding costs less than a latch on every job.
    pub(crate) fn wait_all(&self) {
        while self.pending.load(Ordering::Acquire) != 0 {
            yield_now();
        }
    }
}
