//! Scopes: the jobs spawned in a scope may borrow the data of the caller, because the scope waits
//! for all of them before it returns.

use std::any::Any;
use std::hint;
use std::marker::PhantomData;
use std::mem::{self, MaybeUninit};
use std::panic::{self, AssertUnwindSafe};
use std::process;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use super::job::JobRef;
use crate::system::{Shared, execute};

/// Rounds a waiting thread spins, looking for jobs to run, before it sleeps.
const WAIT_SPIN_ROUNDS: u32 = 64;

/// The payload of a panic, as given by [`panic::catch_unwind`].
type PanicPayload = Box<dyn Any + Send>;

/// A scope in which to spawn jobs, given by [`JobSystem::scope`](crate::JobSystem::scope).
///
/// The jobs may borrow any data that outlives the scope, and spawn more jobs in it. The scope
/// returns once all of them are done.
pub struct Scope<'scope, 'env: 'scope> {
    state: Arc<ScopeState>,
    /// Makes `'scope` and `'env` invariant, as in [`std::thread::Scope`].
    lifetimes: PhantomData<(&'scope mut &'scope (), &'env mut &'env ())>,
}

/// The state of a scope, shared with its jobs.
///
/// Each job holds it through its own `Arc`, so that the last job can still use it after it tells
/// the waiting thread that the scope is done, while that thread returns.
struct ScopeState {
    shared: Arc<Shared>,
    /// Jobs not done yet, plus one for the body of the scope until it returns.
    pending: AtomicUsize,
    /// Set once `pending` reaches zero.
    done: AtomicBool,
    /// The payloads of the jobs that panicked, in the order they panicked.
    ///
    /// Kept rather than dropped by the jobs: dropping a payload can panic, and the scope drops
    /// them only once every job is done.
    panics: Mutex<Vec<PanicPayload>>,
}

/// Aborts the process when dropped.
///
/// Guards the code that must not unwind: an unwinding there would let a job outlive the data it
/// borrows, or let a scope wait forever. It is forgotten at the end of that code.
struct AbortOnUnwind;

impl Drop for AbortOnUnwind {
    fn drop(&mut self) {
        process::abort();
    }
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
        // Once the job is counted, the scope waits for it: it must reach a queue.
        let guard = AbortOnUnwind;
        // Counted before the job is visible to other threads, so that `pending` never reaches
        // zero while it waits in a queue.
        self.state.pending.fetch_add(1, Ordering::Relaxed);
        let state = Arc::clone(&self.state);
        // The wrapper is a function argument while it runs, and so are the references it
        // captures: the compiler may assume they stay valid until it returns, after
        // `complete_one`, when the scope may already be gone. A `MaybeUninit` hides the
        // references of the job from that assumption, as `MaybeDangling` does for the closures
        // of `std::thread::spawn`. They are then valid only while the job itself runs.
        let job = MaybeUninit::new(job);
        let wrapper = move || {
            // SAFETY: `job` was initialised above, and is read only here, once.
            let job = unsafe { job.assume_init() };
            let result = panic::catch_unwind(AssertUnwindSafe(job));
            let guard = AbortOnUnwind;
            if let Err(payload) = result {
                state.keep_panic(payload);
            }
            state.complete_one();
            mem::forget(guard);
        };
        // SAFETY: the job borrows data that outlives the scope, and uses it only in `job`, which
        // is consumed before `complete_one`. `run_scope` returns only once `complete_one` has
        // been called for every job spawned, and nothing between the body and that point can
        // unwind out of it: `AbortOnUnwind` aborts instead.
        let job = unsafe { JobRef::new(wrapper) };
        self.state.shared.push(job);
        mem::forget(guard);
    }
}

impl ScopeState {
    /// Keeps the payload of a panic, to resume it, or drop it, once the scope is done.
    fn keep_panic(&self, payload: PanicPayload) {
        self.panics
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(payload);
    }

    /// Marks one job, or the body, as done, and wakes the waiting thread after the last one.
    fn complete_one(&self) {
        if self.pending.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.done.store(true, Ordering::SeqCst);
            self.shared.wake_waiters();
        }
    }

    /// Runs jobs until the scope is done, sleeping when there are none.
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
                // Read before the last look, so that a job pushed after that look wakes this
                // thread.
                let seen = self.shared.events();
                if let Some(job) = self.shared.find_job() {
                    execute(job);
                    idle_rounds = 0;
                } else {
                    self.shared.sleep_until_done(seen, &self.done);
                }
            }
        }
    }
}

/// Runs `body` with a new scope, waits for all the jobs spawned in it, then resumes the first
/// panic, if any: the panic of the body, or else the first panic of a job.
pub(crate) fn run_scope<'env, F, T>(shared: &Arc<Shared>, body: F) -> T
where
    F: for<'scope> FnOnce(&'scope Scope<'scope, 'env>) -> T,
{
    let scope = Scope {
        state: Arc::new(ScopeState {
            shared: Arc::clone(shared),
            pending: AtomicUsize::new(1),
            done: AtomicBool::new(false),
            panics: Mutex::new(Vec::new()),
        }),
        lifetimes: PhantomData,
    };
    // A panic of the body must not unwind past the scope while its jobs still borrow the data.
    let result = panic::catch_unwind(AssertUnwindSafe(|| body(&scope)));
    let guard = AbortOnUnwind;
    scope.state.complete_one();
    scope.state.wait();
    mem::forget(guard);

    // Every job is done: from here, unwinding is safe.
    let mut job_panics = mem::take(
        &mut *scope
            .state
            .panics
            .lock()
            .unwrap_or_else(PoisonError::into_inner),
    );
    let first_job_panic = (!job_panics.is_empty()).then(|| job_panics.remove(0));
    // The payloads not resumed. Dropping one can panic, which then reaches the caller instead.
    drop(job_panics);
    match (result, first_job_panic) {
        (Err(payload), _) | (Ok(_), Some(payload)) => panic::resume_unwind(payload),
        (Ok(value), None) => value,
    }
}
