//! Scopes: the jobs spawned in a scope may borrow the data of the caller, because the scope waits
//! for all of them before it returns.

use std::any::Any;
use std::hint;
use std::marker::PhantomData;
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread::{self, Thread};

use super::job::JobRef;
use crate::system::{Shared, execute};

/// Rounds a waiting thread spins, looking for jobs to run, before it parks until its scope is
/// done.
const WAIT_SPIN_ROUNDS: u32 = 64;

/// The payload of a panic, as given by [`panic::catch_unwind`].
type PanicPayload = Box<dyn Any + Send>;

/// A scope in which to spawn jobs, given by [`JobSystem::scope`](crate::JobSystem::scope).
///
/// The jobs may borrow any data that outlives the scope, and spawn more jobs in it. The scope
/// returns once all of them are done.
pub struct Scope<'scope, 'env: 'scope> {
    shared: &'scope Shared,
    /// Jobs not done yet, plus one for the body of the scope until it returns.
    pending: AtomicUsize,
    /// Set once `pending` reaches zero, by the last job.
    done: AtomicBool,
    /// The thread that waits for the scope, woken by the last job.
    waiter: Thread,
    /// The payload of the first job that panicked.
    panic: Mutex<Option<PanicPayload>>,
    /// Makes `'scope` and `'env` invariant, as in [`std::thread::Scope`].
    lifetimes: PhantomData<(&'scope mut &'scope (), &'env mut &'env ())>,
}

impl<'scope> Scope<'scope, '_> {
    /// Spawns a job in the scope.
    ///
    /// The job runs on a worker thread, or on a thread waiting for a scope. It may borrow any
    /// data that outlives the scope, and spawn more jobs in it through the scope it captures.
    ///
    /// When the queue of the calling thread is full, the job runs right away, on the calling
    /// thread.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::sync::atomic::{AtomicU32, Ordering};
    ///
    /// # let jobs = fresnel_jobs::JobSystem::new(fresnel_jobs::JobConfig::default())?;
    /// let total = AtomicU32::new(0);
    /// let total = &total;
    /// jobs.scope(|s| {
    ///     for value in [1, 2, 3] {
    ///         s.spawn(move || {
    ///             total.fetch_add(value, Ordering::Relaxed);
    ///             // A job can spawn more jobs in the same scope.
    ///             s.spawn(move || {
    ///                 total.fetch_add(10, Ordering::Relaxed);
    ///             });
    ///         });
    ///     }
    /// });
    /// assert_eq!(total.load(Ordering::Relaxed), 36);
    /// # Ok::<(), std::io::Error>(())
    /// ```
    pub fn spawn<F>(&'scope self, job: F)
    where
        F: FnOnce() + Send + 'scope,
    {
        // Counted before the job is visible to other threads, so that `pending` never reaches
        // zero while it waits in a queue.
        self.pending.fetch_add(1, Ordering::Relaxed);
        let wrapper = move || {
            if let Err(payload) = panic::catch_unwind(AssertUnwindSafe(job)) {
                self.keep_panic(payload);
            }
            self.complete_one();
        };
        // SAFETY: the job borrows the scope and data that outlives it. `run_scope` returns only
        // once `complete_one` has been called for every job spawned, after each job is done with
        // all it borrows.
        let job = unsafe { JobRef::new(wrapper) };
        self.shared.push(job);
    }
}

impl Scope<'_, '_> {
    /// Keeps the payload of the first panic, to resume it once the scope is done.
    fn keep_panic(&self, payload: PanicPayload) {
        let mut slot = self.panic.lock().unwrap_or_else(PoisonError::into_inner);
        if slot.is_none() {
            *slot = Some(payload);
        }
    }

    /// Marks one job, or the body, as done, and wakes the waiting thread after the last one.
    fn complete_one(&self) {
        if self.pending.fetch_sub(1, Ordering::AcqRel) == 1 {
            // The scope may be freed as soon as `done` is set: everything this needs after that
            // is copied out first.
            let waiter = self.waiter.clone();
            self.done.store(true, Ordering::Release);
            waiter.unpark();
        }
    }

    /// Runs jobs until the scope is done, then parks until it is.
    fn wait(&self) {
        fresnel_profile::zone!("wait");
        let mut idle_rounds = 0;
        while !self.done.load(Ordering::Acquire) {
            if let Some(job) = self.shared.find_job() {
                execute(job);
                idle_rounds = 0;
            } else if idle_rounds < WAIT_SPIN_ROUNDS {
                idle_rounds += 1;
                hint::spin_loop();
            } else {
                // Woken by the last job of the scope. Waking up for no reason only loops again.
                thread::park();
            }
        }
    }
}

/// Runs `body` with a new scope, waits for all the jobs spawned in it, then resumes the first
/// panic, if any: the panic of the body, or else the first panic of a job.
pub(crate) fn run_scope<'env, F, T>(shared: &Shared, body: F) -> T
where
    F: for<'scope> FnOnce(&'scope Scope<'scope, 'env>) -> T,
{
    let scope = Scope {
        shared,
        pending: AtomicUsize::new(1),
        done: AtomicBool::new(false),
        waiter: thread::current(),
        panic: Mutex::new(None),
        lifetimes: PhantomData,
    };
    // A panic of the body must not unwind past the scope while its jobs still borrow the data.
    let result = panic::catch_unwind(AssertUnwindSafe(|| body(&scope)));
    scope.complete_one();
    scope.wait();

    let job_panic = scope
        .panic
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    match (result, job_panic) {
        (Err(payload), _) | (Ok(_), Some(payload)) => panic::resume_unwind(payload),
        (Ok(value), None) => value,
    }
}
