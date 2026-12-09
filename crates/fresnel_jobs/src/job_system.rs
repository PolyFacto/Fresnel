//! The pool of worker threads, and its lifetime.

use std::fmt;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use crate::error::Error;
use crate::registry::Registry;
use crate::worker::WorkerThread;

/// Name of worker thread `index` is this prefix followed by the index, as seen in logs and profiles.
const WORKER_NAME_PREFIX: &str = "fresnel-worker-";

/// A pool of worker threads that run jobs in parallel, with work stealing.
///
/// The engine creates one, typically at startup, and passes it to the systems that need parallelism. Every
/// operation ([`join`](Self::join), [`scope`](Self::scope), [`parallel_for`](Self::parallel_for),
/// [`run`](Self::run)) returns once all the work it started is done, so jobs can borrow the caller's data.
///
/// Called from one of the pool's own jobs, an operation runs on that worker, which keeps running other jobs
/// while it waits. Called from any other thread (such as the main thread), it hands the work to the pool and
/// blocks the calling thread until it is done: every core runs a worker, so blocking leaves no core unused.
///
/// The order in which jobs run is not deterministic. Simulation code must produce the same result for every
/// order (see `docs/architecture/jobs.md`).
///
/// Dropping the pool waits for its [detached jobs](Self::spawn), then stops its threads; no other work is in
/// flight then, since every other operation waits for its work.
pub struct JobSystem {
    registry: Arc<Registry>,
    threads: Vec<JoinHandle<()>>,
}

impl JobSystem {
    /// Creates a pool with one worker per logical CPU.
    ///
    /// If the number of CPUs cannot be read, logs a warning and creates a single worker.
    ///
    /// # Errors
    ///
    /// [`Error::SpawnWorker`] if the OS refuses to create a thread.
    pub fn new() -> Result<Self, Error> {
        let worker_count = thread::available_parallelism().unwrap_or_else(|error| {
            fresnel_core::warn!("cannot read the CPU count ({error}): running a single worker");
            NonZeroUsize::MIN
        });
        Self::with_worker_count(worker_count)
    }

    /// Creates a pool with `worker_count` workers.
    ///
    /// # Errors
    ///
    /// [`Error::SpawnWorker`] if the OS refuses to create a thread.
    pub fn with_worker_count(worker_count: NonZeroUsize) -> Result<Self, Error> {
        let (registry, deques) = Registry::new(worker_count.get());
        // Built before spawning, so that an error stops the workers already running when `system` drops.
        let mut system = Self {
            registry,
            threads: Vec::with_capacity(worker_count.get()),
        };
        for (index, deque) in deques.into_iter().enumerate() {
            let registry = Arc::clone(&system.registry);
            let thread = thread::Builder::new()
                .name(format!("{WORKER_NAME_PREFIX}{index}"))
                .spawn(move || WorkerThread::run(registry, index, deque))
                .map_err(|source| Error::SpawnWorker { index, source })?;
            system.threads.push(thread);
        }
        Ok(system)
    }

    /// Number of worker threads.
    #[must_use]
    pub fn worker_count(&self) -> usize {
        self.registry.worker_count()
    }

    pub(crate) fn registry(&self) -> &Registry {
        &self.registry
    }
}

impl fmt::Debug for JobSystem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JobSystem")
            .field("worker_count", &self.worker_count())
            .finish_non_exhaustive()
    }
}

impl Drop for JobSystem {
    fn drop(&mut self) {
        self.registry.terminate();
        for thread in self.threads.drain(..) {
            if thread.join().is_err() {
                fresnel_core::error!("a job system worker panicked outside of any job");
            }
        }
    }
}
