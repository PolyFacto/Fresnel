//! Scoped jobs: spawn any number of jobs borrowing the caller's data, and wait for all of them.

use std::marker::PhantomData;
use std::panic::{self, AssertUnwindSafe};
use std::ptr;
use std::sync::Arc;

use crate::heap_job::HeapJob;
use crate::job_system::JobSystem;
use crate::latch::{CountLatch, Latch};
use crate::panic_slot::PanicSlot;
use crate::registry::Registry;
use crate::worker::WorkerThread;

impl JobSystem {
    /// Calls `op` with a [`Scope`] on which it can spawn jobs, and returns once `op` and every job spawned
    /// (recursively) have finished. Jobs may therefore borrow anything that outlives the call.
    ///
    /// The thread waiting for the jobs runs jobs meanwhile. Each spawned job is one heap allocation: for many
    /// small pieces of work, prefer [`JobSystem::parallel_for`] or [`JobSystem::join`], which allocate nothing.
    ///
    /// # Panics
    ///
    /// Once every job has finished: resumes the panic of `op` if it panicked, else the first panic of a
    /// spawned job.
    ///
    /// ```
    /// let jobs = fresnel_jobs::JobSystem::new()?;
    /// let mut totals = [0_u32; 3];
    /// jobs.scope(|scope| {
    ///     for (index, total) in totals.iter_mut().enumerate() {
    ///         scope.spawn(move |_| *total = index as u32 * 10);
    ///     }
    /// });
    /// assert_eq!(totals, [0, 10, 20]);
    /// # Ok::<(), fresnel_jobs::Error>(())
    /// ```
    pub fn scope<'scope, OP, R>(&self, op: OP) -> R
    where
        OP: FnOnce(&Scope<'scope>) -> R + Send,
        R: Send,
    {
        self.registry().in_worker(|worker| {
            let scope = Scope {
                registry: Arc::clone(worker.registry_arc()),
                // The scope's own count, released when `op` returns.
                pending: CountLatch::new(1, Latch::for_worker(worker.index())),
                panic: PanicSlot::new(),
                _scope: PhantomData,
            };
            let result = panic::catch_unwind(AssertUnwindSafe(|| op(&scope)));
            // SAFETY: `scope` outlives the wait below; this is the count it started with.
            unsafe { CountLatch::decrement(&raw const scope.pending, worker.sleep()) };
            worker.wait_until(scope.pending.latch());
            let value = result.unwrap_or_else(|payload| panic::resume_unwind(payload));
            scope.panic.resume_if_set();
            value
        })
    }
}

/// Spawns jobs that may borrow data living at least as long as `'scope`; see [`JobSystem::scope`].
#[derive(Debug)]
pub struct Scope<'scope> {
    /// The pool the jobs run on.
    registry: Arc<Registry>,
    /// Jobs not finished yet, plus one for the scope's body while it runs.
    pending: CountLatch,
    panic: PanicSlot,
    /// Makes `'scope` invariant, so that it cannot shrink to let a job borrow something shorter-lived.
    _scope: PhantomData<&'scope mut &'scope ()>,
}

impl<'scope> Scope<'scope> {
    /// Queues `job` to run on the pool. It receives the scope, so it can spawn more jobs.
    pub fn spawn<F>(&self, job: F)
    where
        F: FnOnce(&Scope<'scope>) + Send + 'scope,
    {
        self.pending.increment();
        let scope = ScopePtr(self);
        let wrapper = move |worker: &WorkerThread| {
            // SAFETY: the scope waits for this job's count before it returns, so it is alive.
            let scope = unsafe { scope.get() };
            if let Err(payload) = panic::catch_unwind(AssertUnwindSafe(|| job(scope))) {
                scope.panic.store(payload);
            }
            // SAFETY: this job's count keeps the scope alive until this call, after which it is not used.
            unsafe { CountLatch::decrement(&raw const scope.pending, worker.sleep()) };
        };
        // SAFETY: the job is pushed to a queue, which hands it to exactly one worker; the scope waits for it,
        // so everything it borrows outlives it.
        let job_ref = unsafe { HeapJob::into_job_ref(wrapper) };
        WorkerThread::with_current(|current| match current {
            Some(worker) if ptr::eq(worker.registry(), &*self.registry) => worker.push(job_ref),
            // A scope reference sent to another thread: hand the job to the pool from outside.
            _ => self.registry.inject(job_ref),
        });
    }
}

/// A pointer to a scope, sent to the jobs it spawns.
struct ScopePtr<'scope>(*const Scope<'scope>);

// SAFETY: jobs only use the scope through `&Scope`, and `Scope` is `Sync`.
unsafe impl Send for ScopePtr<'_> {}

impl<'scope> ScopePtr<'scope> {
    /// # Safety
    ///
    /// The scope must still be alive.
    const unsafe fn get<'a>(&self) -> &'a Scope<'scope> {
        // SAFETY: alive per this function's contract.
        unsafe { &*self.0 }
    }
}
