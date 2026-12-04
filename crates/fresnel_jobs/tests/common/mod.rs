//! Helpers shared by the tests of the job system.

use fresnel_jobs::{JobConfig, JobSystem};

/// Starts a job system with `worker_count` workers.
pub fn job_system(worker_count: usize) -> JobSystem {
    JobSystem::new(JobConfig { worker_count }).expect("the worker threads start")
}
