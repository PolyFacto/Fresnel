//! Fork-join: run two closures in parallel and wait for both.

use std::panic::{self, AssertUnwindSafe};

use crate::job_system::JobSystem;
use crate::latch::Latch;
use crate::stack_job::StackJob;
use crate::worker::WorkerThread;

impl JobSystem {
    /// Runs `a` and `b`, in parallel when a worker is free, and returns both results.
    ///
    /// `a` runs on the current worker; `b` is queued for others to steal, and runs on the current worker too
    /// if nobody took it by the time `a` returns. Neither is allocated: the cost of a `join` is a few atomic
    /// operations, so it suits recursive splits down to small pieces of work.
    ///
    /// # Panics
    ///
    /// If `a` or `b` panics, the panic is resumed here once both have finished (`a`'s if both panicked).
    ///
    /// ```
    /// let jobs = fresnel_jobs::JobSystem::new()?;
    /// let values = [1, 2, 3, 4];
    /// let (left, right) = values.split_at(2);
    /// let (left_sum, right_sum) = jobs.join(|| left.iter().sum::<i32>(), || right.iter().sum::<i32>());
    /// assert_eq!(left_sum + right_sum, 10);
    /// # Ok::<(), fresnel_jobs::Error>(())
    /// ```
    pub fn join<A, B, RA, RB>(&self, a: A, b: B) -> (RA, RB)
    where
        A: FnOnce() -> RA + Send,
        B: FnOnce() -> RB + Send,
        RA: Send,
        RB: Send,
    {
        self.registry()
            .in_worker(|worker| join_on(worker, |_| a(), |_| b()))
    }
}

/// [`JobSystem::join`] on `worker`; each closure receives the worker it runs on.
pub(crate) fn join_on<A, B, RA, RB>(worker: &WorkerThread, a: A, b: B) -> (RA, RB)
where
    A: FnOnce(&WorkerThread) -> RA + Send,
    B: FnOnce(&WorkerThread) -> RB + Send,
    RA: Send,
    RB: Send,
{
    let job_b = StackJob::new(b, Latch::for_worker(worker.index()));
    // SAFETY: `job_b` stays in this frame until it has run: it is either taken back from the deque below, or
    // waited for. `a` cannot unwind past this frame: its panic is caught.
    let job_b_ref = unsafe { job_b.as_job_ref() };
    worker.push(job_b_ref);
    let result_a = panic::catch_unwind(AssertUnwindSafe(|| a(worker)));
    let result_b = loop {
        if job_b.latch().is_set() {
            break job_b.into_result();
        }
        match worker.pop() {
            Some(job) if job == job_b_ref => break job_b.run_inline(worker),
            // `a` waits for everything it queues, so `job_b` should be on top; run anything else first.
            Some(job) => worker.execute(job),
            None => {
                worker.wait_until(job_b.latch());
                break job_b.into_result();
            }
        }
    };
    match (result_a, result_b) {
        (Ok(value_a), Ok(value_b)) => (value_a, value_b),
        (Err(payload), _) | (_, Err(payload)) => panic::resume_unwind(payload),
    }
}
