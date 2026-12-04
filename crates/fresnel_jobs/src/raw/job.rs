//! Type-erased jobs: a closure moved to the heap, behind a single pointer that the queues can
//! store in one atomic word.

use std::ptr::NonNull;

/// The first field of every job on the heap: the function that runs the job and frees it.
///
/// `repr(C)` keeps it at the start of [`HeapJob`], so that a pointer to the job is also a pointer
/// to its header.
#[repr(C)]
pub(super) struct JobHeader {
    execute: unsafe fn(NonNull<JobHeader>),
}

/// A closure on the heap, behind its header.
#[repr(C)]
struct HeapJob<F> {
    header: JobHeader,
    func: F,
}

/// A job ready to run once, on any thread.
///
/// It is neither `Copy` nor `Clone`: running it consumes it, so it runs at most once. A job that
/// is never run is leaked: every job is run, because every scope waits for its jobs.
pub(crate) struct JobRef {
    header: NonNull<JobHeader>,
}

// SAFETY: `JobRef::new` only accepts `Send` closures, and a `JobRef` gives access to its closure
// only to the single thread that runs it.
unsafe impl Send for JobRef {}

impl JobRef {
    /// Moves `func` to the heap, as a job.
    ///
    /// # Safety
    ///
    /// The job must run before the end of every lifetime `func` borrows data for: the job erases
    /// them, so nothing else keeps that data alive.
    pub(crate) unsafe fn new<F: FnOnce() + Send>(func: F) -> Self {
        let job = Box::new(HeapJob {
            header: JobHeader {
                execute: execute::<F>,
            },
            func,
        });
        Self {
            header: NonNull::from(Box::leak(job)).cast::<JobHeader>(),
        }
    }

    /// Runs the job and frees it.
    pub(crate) fn run(self) {
        // SAFETY: `header` points to the header of a job made by `new` and not run yet, because
        // running a `JobRef` consumes it and `from_raw` never duplicates one.
        let execute = unsafe { self.header.as_ref() }.execute;
        // SAFETY: `execute` is the function `new` paired with this very job, which is still
        // alive (see above).
        unsafe { execute(self.header) };
    }

    /// Turns the job into a raw pointer, to store it in a queue.
    pub(super) fn into_raw(self) -> *mut JobHeader {
        self.header.as_ptr()
    }

    /// Turns a raw pointer made by [`JobRef::into_raw`] back into a job.
    ///
    /// # Safety
    ///
    /// `raw` comes from `into_raw`, and each pointer `into_raw` returns is turned back into a job
    /// at most once.
    pub(super) unsafe fn from_raw(raw: *mut JobHeader) -> Self {
        // SAFETY: `into_raw` returns the pointer of a `NonNull`, which is never null.
        let header = unsafe { NonNull::new_unchecked(raw) };
        Self { header }
    }
}

/// Runs the closure of a `HeapJob<F>` and frees the job.
///
/// # Safety
///
/// `header` points to the header of a live `HeapJob<F>` made by `JobRef::new`, which is never
/// used again.
unsafe fn execute<F: FnOnce()>(header: NonNull<JobHeader>) {
    // SAFETY: the header is the first field of a `repr(C)` `HeapJob<F>`, boxed by `JobRef::new`,
    // so the pointer to it is the pointer of that box. The caller guarantees the box is still
    // alive and never used again.
    let job = unsafe { Box::from_raw(header.cast::<HeapJob<F>>().as_ptr()) };
    (job.func)();
}

#[cfg(test)]
pub(super) mod test_jobs {
    //! Jobs that count how many times they run, for the tests of the queues.

    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::JobRef;

    /// One counter per job.
    pub(in crate::raw) fn counters(count: usize) -> Arc<[AtomicUsize]> {
        (0..count).map(|_| AtomicUsize::new(0)).collect()
    }

    /// A job that increments `counters[index]`.
    pub(in crate::raw) fn counting_job(counters: &Arc<[AtomicUsize]>, index: usize) -> JobRef {
        let counters = Arc::clone(counters);
        // SAFETY: the closure owns all its data, so it borrows nothing that could end before it
        // runs.
        unsafe {
            JobRef::new(move || {
                counters[index].fetch_add(1, Ordering::Relaxed);
            })
        }
    }

    /// Checks that every job ran exactly once.
    pub(in crate::raw) fn assert_each_ran_once(counters: &[AtomicUsize]) {
        for (index, counter) in counters.iter().enumerate() {
            assert_eq!(counter.load(Ordering::Relaxed), 1, "job {index}");
        }
    }
}
