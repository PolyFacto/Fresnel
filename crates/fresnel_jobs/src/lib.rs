//! Job system of the Fresnel engine: runs work in parallel on a pool of worker threads, with
//! lock-free, work-stealing queues.
//!
//! A [`JobSystem`] owns the worker threads. Jobs are spawned in a [`Scope`]: they may borrow the
//! data of the caller, and the scope returns only once all of them are done. While it waits, the
//! calling thread runs jobs too, so scopes can be opened inside jobs.
//!
//! Each worker has its own queue of jobs: the jobs a worker spawns go to its queue, and the jobs
//! spawned by other threads go to a shared queue. An idle worker takes jobs from its own queue
//! first, then from the shared queue, then steals them from the queues of the other workers. When
//! there is no job at all, it sleeps until one is spawned.
//!
//! The workers and the jobs show up in Tracy through `fresnel_profile`. How to use the job system
//! from engine code is described in `docs/engine/procedures/jobs.md`.
//!
//! # Examples
//!
//! ```
//! use fresnel_jobs::{JobConfig, JobSystem};
//!
//! let jobs = JobSystem::new(JobConfig::default())?;
//! let mut chunks = vec![[1_u32; 64]; 8];
//! jobs.scope(|s| {
//!     for chunk in &mut chunks {
//!         s.spawn(move || chunk.iter_mut().for_each(|value| *value += 1));
//!     }
//! });
//! assert!(chunks.iter().flatten().all(|&value| value == 2));
//! # Ok::<(), std::io::Error>(())
//! ```

mod padded;
#[expect(
    unsafe_code,
    reason = "type-erased jobs borrowing the data of their scope, and lock-free queues"
)]
mod raw;
mod system;

pub use raw::Scope;
pub use system::{JobConfig, JobSystem};
