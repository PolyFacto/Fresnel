//! Job system of the Fresnel engine: a lock-free, work-stealing pool of worker threads.
//!
//! A [`JobSystem`] runs one worker thread per logical CPU. Engine systems hand it work through:
//!
//! - [`JobSystem::join`]: two closures in parallel (fork-join), the building block of recursive splits;
//! - [`JobSystem::parallel_for`] and [`JobSystem::parallel_for_mut`]: a loop over a slice, in batches, and
//!   [`JobSystem::parallel_for_split`] over anything [`Splittable`] (several slices cut together);
//! - [`JobSystem::parallel_sort`]: a slice sorted in batches at the same time, then merged;
//! - [`JobSystem::scope`]: any number of jobs ([`Scope::spawn`]) borrowing the caller's data;
//! - [`JobSystem::run`]: a [`TaskGraph`] of tasks with dependencies, built once and run every frame;
//! - [`JobSystem::run_graph`]: a [`DependencyGraph`] of values, each visited after those it depends on, by a
//!   function that borrows data for that run only (the ECS scheduler's systems and their world);
//! - [`JobSystem::spawn`]: a job run in the background, waited for by nobody (asset loading).
//!
//! Each call but `spawn` returns once its work is done, so jobs can borrow local data without copies or
//! reference counting. A worker waiting for jobs runs other jobs meanwhile, so jobs may wait for jobs without
//! deadlocking the pool. A panic in a job is resumed on the thread that waits for it.
//!
//! No lock is taken anywhere: each worker owns a Chase-Lev deque that others steal from, external threads
//! submit through a lock-free injector, completion is signalled through atomic latches, and idle workers sleep
//! through the OS primitive behind `std::thread::park`. These primitives are model-checked with `loom` and
//! their `unsafe` code runs under Miri in CI.
//!
//! # Features
//!
//! - `profiling`: records each worker's idle time as `jobs.idle` zones and counts jobs run (`jobs.executed`)
//!   and stolen (`jobs.stolen`), through `fresnel_core`'s profiling.
//!
//! Design notes: `docs/architecture/jobs.md`.

mod deque;
mod detached;
mod error;
mod graph;
mod heap_job;
mod injector;
mod job;
mod job_system;
mod join;
mod latch;
mod panic_slot;
mod parallel_for;
mod parallel_sort;
mod registry;
mod scope;
mod sleep;
mod stack_job;
mod sync;
mod worker;

pub use error::Error;
pub use graph::{DependencyGraph, TaskGraph, TaskId};
pub use job_system::JobSystem;
pub use parallel_for::Splittable;
pub use scope::Scope;
