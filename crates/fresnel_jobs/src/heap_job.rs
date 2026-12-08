//! A job allocated on the heap, freed when it runs: for jobs whose creator does not wait for each one
//! individually (scope spawns).

use std::ptr::NonNull;

use crate::job::{JobHeader, JobRef};
use crate::worker::WorkerThread;

#[repr(C)]
pub(crate) struct HeapJob<F> {
    /// First field, so that the header's address is the job's (see `job.rs`).
    header: JobHeader,
    func: F,
}

impl<F> HeapJob<F>
where
    F: FnOnce(&WorkerThread) + Send,
{
    /// Allocates the job and returns it, ready to push.
    ///
    /// # Safety
    ///
    /// The job must be executed exactly once (it is freed then), before anything `func` borrows goes away.
    pub(crate) unsafe fn into_job_ref(func: F) -> JobRef {
        let job = NonNull::from(Box::leak(Box::new(Self {
            header: JobHeader::new(Self::execute),
            func,
        })));
        // SAFETY: `job` is a live allocation starting with its header (`repr(C)`); it stays alive until
        // `execute` frees it, and the caller guarantees it runs exactly once.
        unsafe { JobRef::new(job.cast()) }
    }

    /// Runs the job that starts at `header` and frees it.
    ///
    /// # Safety
    ///
    /// `header` must come from [`HeapJob::into_job_ref`] for this `F`, and the job must not have run.
    unsafe fn execute(header: NonNull<JobHeader>, worker: &WorkerThread) {
        // SAFETY: the job came from `Box::leak` in `into_job_ref` and runs once: this is its only owner.
        let job = unsafe { Box::from_raw(header.cast::<Self>().as_ptr()) };
        // Moved out first, so the allocation is freed before the job runs.
        let Self { func, .. } = *job;
        func(worker);
    }
}
