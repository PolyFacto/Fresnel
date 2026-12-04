//! Runs a few frames of jobs on the job system, to check that the workers and the jobs show up in
//! Tracy.
//!
//! Run it with `cargo run -p fresnel_jobs --example frames --features fresnel_profile/tracy`, as
//! described in `docs/engine/procedures/jobs.md`.

use std::thread;
use std::time::Duration;

use fresnel_jobs::{JobConfig, JobSystem};

const FRAME_COUNT: u32 = 60;
const JOBS_PER_FRAME: u32 = 16;
const JOB_DURATION: Duration = Duration::from_millis(1);

fn main() {
    fresnel_profile::set_thread_name("main");
    let jobs = JobSystem::new(JobConfig::default()).expect("the worker threads start");
    for _ in 0..FRAME_COUNT {
        run_frame(&jobs);
        fresnel_profile::mark_frame();
    }
}

fn run_frame(jobs: &JobSystem) {
    fresnel_profile::zone!("frame");
    jobs.scope(|s| {
        for _ in 0..JOBS_PER_FRAME {
            s.spawn(|| thread::sleep(JOB_DURATION));
        }
    });
}
