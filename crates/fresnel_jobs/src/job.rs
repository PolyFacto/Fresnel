//! Type-erased jobs: what the deques, the injector and the workers move around.
//!
//! Every job type (`StackJob`, `HeapJob`, task graph nodes) is `#[repr(C)]` and starts with a [`JobHeader`].
//! A job is addressed by a single pointer to that header, so a queue slot is one `AtomicPtr`: reading a slot
//! can never observe a torn value, and the queues need no `UnsafeCell`.

use std::ptr::NonNull;

use crate::worker::WorkerThread;

/// Runs the job whose header is at the given address, on the given worker.
type ExecuteFn = unsafe fn(NonNull<JobHeader>, &WorkerThread);

/// First field of every job: how to run it.
#[repr(C)]
#[derive(Debug)]
pub(crate) struct JobHeader {
    execute: ExecuteFn,
}

impl JobHeader {
    /// A header whose job runs with `execute`.
    ///
    /// `execute` receives the address of the header, which is also the address of the job containing it.
    pub(crate) const fn new(execute: ExecuteFn) -> Self {
        Self { execute }
    }
}

/// A submitted job, not yet executed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct JobRef(NonNull<JobHeader>);

// SAFETY: a `JobRef` carries a job from the thread that submits it to the thread that runs it. Every job type
// only wraps closures and results that are `Send`, and is accessed by one thread at a time (see `JobRef::new`).
unsafe impl Send for JobRef {}

impl JobRef {
    /// Wraps the address of a job's header.
    ///
    /// # Safety
    ///
    /// `header` must be the address of a [`JobHeader`] that starts a job its `execute` function accepts (the
    /// pointer must be valid for the whole job, not only its header). The job must stay alive and in place
    /// until it has been executed, and be executed exactly once.
    pub(crate) const unsafe fn new(header: NonNull<JobHeader>) -> Self {
        Self(header)
    }

    /// The address stored in queue slots.
    pub(crate) const fn as_ptr(self) -> *mut JobHeader {
        self.0.as_ptr()
    }

    /// Rebuilds a job from a queue slot; `None` for an empty slot.
    ///
    /// # Safety
    ///
    /// A non-null `pointer` must come from [`JobRef::as_ptr`] of a job that has not been executed yet.
    pub(crate) const unsafe fn from_ptr(pointer: *mut JobHeader) -> Option<Self> {
        match NonNull::new(pointer) {
            Some(header) => Some(Self(header)),
            None => None,
        }
    }

    /// Runs the job on `worker`.
    ///
    /// # Safety
    ///
    /// Must be called at most once per job (the contract of [`JobRef::new`] makes the job alive until then).
    pub(crate) unsafe fn execute(self, worker: &WorkerThread) {
        // SAFETY: the header is alive until the job runs (contract of `JobRef::new`).
        let execute = unsafe { self.0.as_ref() }.execute;
        // SAFETY: `execute` is the function this job was built for, called once (contract of this function).
        unsafe { execute(self.0, worker) };
    }
}

/// Jobs that are queued and compared, never executed: for testing the queues.
#[cfg(test)]
pub(crate) mod test_support {
    use super::{JobHeader, JobRef, NonNull, WorkerThread};

    fn never_executed(_: NonNull<JobHeader>, _: &WorkerThread) {
        unreachable!("queue tests never execute their jobs");
    }

    /// `count` distinct headers; [`job_ref`] turns each into a job.
    pub(crate) fn headers(count: usize) -> Box<[JobHeader]> {
        (0..count).map(|_| JobHeader::new(never_executed)).collect()
    }

    /// The job at `header`, which must outlive every queue it goes through.
    pub(crate) fn job_ref(header: &JobHeader) -> JobRef {
        // SAFETY: the test keeps the headers alive while the queues hold them, and never executes them.
        unsafe { JobRef::new(NonNull::from(header)) }
    }
}
