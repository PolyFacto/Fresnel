//! The job system: the worker threads, how they find jobs, and how they sleep when there are none.

use std::cell::OnceCell;
use std::io;
use std::num::NonZero;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};

use crate::padded::CachePadded;
use crate::raw::{self, Deque, Injector, JobRef, Scope, Steal, Stealer};

/// Jobs a worker's deque holds before the jobs it spawns run right away instead.
const DEQUE_CAPACITY: usize = 4096;
/// Jobs the injector holds before the jobs spawned outside the workers run right away instead.
const INJECTOR_CAPACITY: usize = 4096;
/// Rounds an idle worker looks for jobs, yielding between them, before it goes to sleep: a few
/// tens of microseconds. Waking a sleeping worker takes the operating system tens of microseconds
/// more, but looking longer would use the CPU while there is no work.
const IDLE_ROUNDS_BEFORE_SLEEP: u32 = 64;

/// The settings of a [`JobSystem`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JobConfig {
    /// Number of worker threads.
    ///
    /// With none, every job runs on the thread that waits for its scope.
    pub worker_count: usize,
}

impl Default for JobConfig {
    /// One worker per logical core but one, left to the thread that spawns the jobs and helps
    /// running them while it waits.
    fn default() -> Self {
        let cores = thread::available_parallelism().map_or(1, NonZero::get);
        Self {
            worker_count: cores.saturating_sub(1),
        }
    }
}

/// A pool of worker threads that run jobs in parallel.
///
/// Jobs are spawned in a [`Scope`], given by [`JobSystem::scope`]. Each worker has its own queue
/// of jobs, and an idle worker steals jobs from the queues of the others. Each worker shows up in
/// Tracy as `worker N`, and each job as a `job` zone.
///
/// Dropping the job system stops its workers and waits for them to exit.
pub struct JobSystem {
    shared: Arc<Shared>,
    workers: Vec<JoinHandle<()>>,
}

impl JobSystem {
    /// Starts the worker threads.
    ///
    /// # Errors
    ///
    /// Returns the error of the operating system when a worker thread cannot be started. The
    /// workers already started are stopped.
    pub fn new(config: JobConfig) -> io::Result<Self> {
        let (deques, stealers): (Vec<Deque>, Vec<Stealer>) = (0..config.worker_count)
            .map(|_| Deque::new(DEQUE_CAPACITY))
            .unzip();
        let shared = Arc::new(Shared {
            injector: Injector::new(INJECTOR_CAPACITY),
            stealers: stealers.into_boxed_slice(),
            events: CachePadded(AtomicUsize::new(0)),
            sleeping: AtomicUsize::new(0),
            waiting: AtomicUsize::new(0),
            shutdown: AtomicBool::new(false),
            sleep_lock: Mutex::new(()),
            wake: Condvar::new(),
            wake_waiters: Condvar::new(),
        });
        let mut system = Self {
            shared,
            workers: Vec::with_capacity(config.worker_count),
        };
        for (index, deque) in deques.into_iter().enumerate() {
            let shared = Arc::clone(&system.shared);
            let name = format!("worker {index}");
            let worker = thread::Builder::new()
                .name(name.clone())
                .spawn(move || run_worker(&shared, index, deque, &name))?;
            system.workers.push(worker);
        }
        Ok(system)
    }

    /// The number of worker threads.
    #[must_use]
    pub fn worker_count(&self) -> usize {
        self.workers.len()
    }

    /// Runs `body` with a scope in which to spawn jobs, and returns once all of them are done.
    ///
    /// The jobs may borrow any data that outlives the call, like with [`std::thread::scope`].
    /// While it waits, the calling thread runs jobs too.
    ///
    /// # Panics
    ///
    /// Resumes the panic of `body`, or else of the first job that panicked, once all the jobs
    /// are done.
    ///
    /// # Examples
    ///
    /// ```
    /// use fresnel_jobs::{JobConfig, JobSystem};
    ///
    /// let jobs = JobSystem::new(JobConfig::default())?;
    /// let mut values = vec![1, 2, 3, 4];
    /// jobs.scope(|s| {
    ///     for value in &mut values {
    ///         s.spawn(move || *value *= 2);
    ///     }
    /// });
    /// assert_eq!(values, [2, 4, 6, 8]);
    /// # Ok::<(), std::io::Error>(())
    /// ```
    pub fn scope<'env, F, T>(&self, body: F) -> T
    where
        F: for<'scope> FnOnce(&'scope Scope<'scope, 'env>) -> T,
    {
        raw::run_scope(&self.shared, body)
    }
}

impl Drop for JobSystem {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::SeqCst);
        {
            // Taken so that no worker is between its last check of `shutdown` and its sleep.
            let _guard = self.shared.lock_sleep();
            self.shared.wake.notify_all();
        }
        for worker in self.workers.drain(..) {
            // A worker never panics: the panics of the jobs are caught by their scope.
            let _ = worker.join();
        }
    }
}

/// The state of a job system shared by its workers and its scopes.
pub(crate) struct Shared {
    /// The jobs spawned by threads that are not workers of this system.
    injector: Injector,
    /// The thieves' end of the deque of each worker, by worker index.
    stealers: Box<[Stealer]>,
    /// Counts the jobs pushed, so that a thread going to sleep sees whether one came in since it
    /// last looked.
    events: CachePadded<AtomicUsize>,
    /// Workers asleep, or about to be.
    sleeping: AtomicUsize,
    /// Threads waiting for a scope asleep, or about to be.
    waiting: AtomicUsize,
    shutdown: AtomicBool,
    sleep_lock: Mutex<()>,
    /// Wakes the workers asleep.
    wake: Condvar,
    /// Wakes the threads waiting for a scope asleep: for a new job, or when a scope is done.
    wake_waiters: Condvar,
}

/// What a worker thread knows about itself.
struct WorkerContext {
    /// The address of the [`Shared`] of its job system, to tell it apart from other job systems.
    system: usize,
    index: usize,
    deque: Deque,
}

thread_local! {
    /// Set on worker threads only, once, when they start.
    static WORKER: OnceCell<WorkerContext> = const { OnceCell::new() };
}

impl Shared {
    fn address(&self) -> usize {
        ptr::from_ref(self).addr()
    }

    /// Pushes a job: on the deque of the calling thread if it is a worker of this system, on the
    /// injector otherwise. Runs it right away when that queue is full.
    pub(crate) fn push(&self, job: JobRef) {
        let pushed = WORKER.with(|worker| match worker.get() {
            Some(context) if context.system == self.address() => context.deque.push(job),
            _ => self.injector.push(job),
        });
        match pushed {
            Ok(()) => self.notify(),
            Err(job) => execute(job),
        }
    }

    /// Finds a job for the calling thread: from its own deque if it is a worker of this system,
    /// then from the injector, then stolen from the deque of a worker.
    pub(crate) fn find_job(&self) -> Option<JobRef> {
        let (own_job, first_victim) = WORKER.with(|worker| match worker.get() {
            Some(context) if context.system == self.address() => {
                (context.deque.pop(), context.index + 1)
            }
            _ => (None, 0),
        });
        own_job
            .or_else(|| self.injector.pop())
            .or_else(|| self.steal(first_victim))
    }

    /// Steals a job from the workers, starting with `first_victim`, so that the thieves spread
    /// over the workers instead of all hitting the first one.
    fn steal(&self, first_victim: usize) -> Option<JobRef> {
        let count = self.stealers.len();
        loop {
            let mut contended = false;
            for offset in 0..count {
                match self.stealers[(first_victim + offset) % count].steal() {
                    Steal::Success(job) => return Some(job),
                    Steal::Retry => contended = true,
                    Steal::Empty => {}
                }
            }
            // Only a deque found empty is empty: one lost to another thief may hold more jobs.
            if !contended {
                return None;
            }
        }
    }

    /// The number of jobs pushed so far, to give to [`Shared::sleep_until_done`].
    pub(crate) fn events(&self) -> usize {
        self.events.load(Ordering::SeqCst)
    }

    /// Wakes a sleeping thread, if any, for a job just pushed: a worker, or else a thread waiting
    /// for a scope, which runs jobs too.
    fn notify(&self) {
        // Pairs with `sleep` and `sleep_until_done`: either the sleeper sees the new event and
        // stays awake, or this sees the sleeper and wakes it.
        self.events.fetch_add(1, Ordering::SeqCst);
        if self.sleeping.load(Ordering::SeqCst) > 0 {
            let _guard = self.lock_sleep();
            self.wake.notify_one();
        } else if self.waiting.load(Ordering::SeqCst) > 0 {
            let _guard = self.lock_sleep();
            self.wake_waiters.notify_one();
        }
    }

    /// Wakes the threads waiting for a scope, after `done` of a scope was set.
    pub(crate) fn wake_waiters(&self) {
        // Pairs with `sleep_until_done`, like `notify`.
        if self.waiting.load(Ordering::SeqCst) > 0 {
            let _guard = self.lock_sleep();
            // Only the thread waiting for that scope needs it, but it cannot be told apart: the
            // others go back to sleep.
            self.wake_waiters.notify_all();
        }
    }

    /// Sleeps a worker until a job is pushed after `seen` was read from `events`, or until
    /// shutdown.
    fn sleep(&self, seen: usize) {
        let mut guard = self.lock_sleep();
        self.sleeping.fetch_add(1, Ordering::SeqCst);
        while self.events.load(Ordering::SeqCst) == seen && !self.shutdown.load(Ordering::SeqCst) {
            guard = self
                .wake
                .wait(guard)
                .unwrap_or_else(PoisonError::into_inner);
        }
        self.sleeping.fetch_sub(1, Ordering::SeqCst);
    }

    /// Sleeps a thread waiting for a scope until a job is pushed after `seen` was read from
    /// `events`, or until `done` is set.
    pub(crate) fn sleep_until_done(&self, seen: usize, done: &AtomicBool) {
        let mut guard = self.lock_sleep();
        self.waiting.fetch_add(1, Ordering::SeqCst);
        while self.events.load(Ordering::SeqCst) == seen && !done.load(Ordering::SeqCst) {
            guard = self
                .wake_waiters
                .wait(guard)
                .unwrap_or_else(PoisonError::into_inner);
        }
        self.waiting.fetch_sub(1, Ordering::SeqCst);
    }

    fn lock_sleep(&self) -> MutexGuard<'_, ()> {
        self.sleep_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// Runs a job, measured in Tracy.
pub(crate) fn execute(job: JobRef) {
    fresnel_profile::zone!("job");
    job.run();
}

/// The loop of a worker thread: runs jobs, sleeps when there are none, exits on shutdown.
fn run_worker(shared: &Shared, index: usize, deque: Deque, name: &str) {
    fresnel_profile::set_thread_name(name);
    WORKER.with(|worker| {
        let context = WorkerContext {
            system: shared.address(),
            index,
            deque,
        };
        assert!(
            worker.set(context).is_ok(),
            "a new thread is not a worker yet"
        );
    });

    'work: loop {
        for _ in 0..IDLE_ROUNDS_BEFORE_SLEEP {
            if let Some(job) = shared.find_job() {
                execute(job);
                continue 'work;
            }
            thread::yield_now();
        }
        // Read before the last look, so that a job pushed after that look wakes the worker.
        let seen = shared.events.load(Ordering::SeqCst);
        if let Some(job) = shared.find_job() {
            execute(job);
            continue;
        }
        if shared.shutdown.load(Ordering::SeqCst) {
            return;
        }
        shared.sleep(seen);
    }
}
