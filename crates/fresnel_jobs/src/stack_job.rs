//! A job that lives on the stack of the thread waiting for it: no allocation.
//!
//! Used for the second half of a `join` and for the root job an external thread hands to the pool. The waiter
//! keeps the job in its stack frame until the job's latch is set, or until it takes the job back from its own
//! deque before anyone stole it.

use std::cell::UnsafeCell;
use std::panic::{self, AssertUnwindSafe};
use std::ptr::NonNull;
use std::thread;

use fresnel_core::profile_count;

use crate::job::{JobHeader, JobRef};
use crate::latch::Latch;
use crate::worker::{EXECUTED_COUNTER, WorkerThread};

#[repr(C)]
#[derive(Debug)]
pub(crate) struct StackJob<F, R> {
    /// First field, so that the header's address is the job's (see `job.rs`).
    header: JobHeader,
    /// Taken out by whoever runs the job.
    func: UnsafeCell<Option<F>>,
    /// Written by the thread that runs the job, before it sets the latch.
    result: UnsafeCell<Option<thread::Result<R>>>,
    latch: Latch,
}

impl<F, R> StackJob<F, R>
where
    F: FnOnce(&WorkerThread) -> R + Send,
    R: Send,
{
    pub(crate) const fn new(func: F, latch: Latch) -> Self {
        Self {
            header: JobHeader::new(Self::execute),
            func: UnsafeCell::new(Some(func)),
            result: UnsafeCell::new(None),
            latch,
        }
    }

    /// The job, to push to a deque or the injector.
    ///
    /// # Safety
    ///
    /// The job must not move nor be dropped before it has run, which is when its latch is set, unless the
    /// caller takes it back from the queue it pushed it to before anyone else did.
    pub(crate) unsafe fn as_job_ref(&self) -> JobRef {
        // SAFETY: the pointer covers the whole job, which starts with its header (`repr(C)`); the caller
        // keeps it alive and in place until it runs.
        unsafe { JobRef::new(NonNull::from(self).cast()) }
    }

    pub(crate) const fn latch(&self) -> &Latch {
        &self.latch
    }

    /// Runs the job on the current thread: it was taken back from the deque before anyone stole it.
    pub(crate) fn run_inline(self, worker: &WorkerThread) -> thread::Result<R> {
        profile_count!(EXECUTED_COUNTER, 1);
        let func = self
            .func
            .into_inner()
            .expect("a job taken back from the deque has not run");
        panic::catch_unwind(AssertUnwindSafe(|| func(worker)))
    }

    /// The result of the job, once its latch is set.
    pub(crate) fn into_result(self) -> thread::Result<R> {
        debug_assert!(self.latch.is_set(), "the job has not run yet");
        self.result
            .into_inner()
            .expect("a job sets its latch after storing its result")
    }

    /// Runs the job that starts at `header`, then sets its latch.
    ///
    /// # Safety
    ///
    /// `header` must come from [`StackJob::as_job_ref`] for this `F` and `R`, and the job must not have run.
    unsafe fn execute(header: NonNull<JobHeader>, worker: &WorkerThread) {
        // SAFETY: the job is alive until its latch is set (contract of `as_job_ref`), and `header` points to
        // the whole job.
        let job = unsafe { header.cast::<Self>().as_ref() };
        // SAFETY: only the thread running the job touches `func` and `result` until the latch is set; the
        // waiter reads `result` after.
        let func = unsafe { (*job.func.get()).take() }.expect("a job runs once");
        let result = panic::catch_unwind(AssertUnwindSafe(|| func(worker)));
        // SAFETY: as above.
        unsafe { *job.result.get() = Some(result) };
        // SAFETY: the latch is alive until set, then never used again by this thread.
        unsafe { Latch::set(&raw const job.latch, worker.sleep()) };
    }
}
