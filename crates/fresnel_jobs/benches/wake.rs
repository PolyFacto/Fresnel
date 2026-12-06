//! Measures the latency from spawning the jobs of a scope to the workers running them: from
//! workers asleep, as at the start of a frame, then from workers still awake, as right after
//! another scope.
//!
//! Each scope spawns one job per thread: every worker, and the thread that waits for the scope.
//! Each job notes when it starts, then waits until every job started, so that each thread runs
//! one of them. The benchmark prints, over many scopes, when the first job, half of the jobs and
//! all of them started, counted from the start of the scope.
//!
//! It prints percentiles rather than a mean: a worker sometimes waits several milliseconds for
//! its core, which would hide the usual latency in a mean.
//!
//! Run with `cargo bench -p fresnel_jobs`.

use std::hint;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use fresnel_jobs::{JobConfig, JobSystem};

/// The pause before each scope measured from workers asleep: far longer than a worker looks for
/// jobs before it sleeps, a few tens of microseconds, and shorter than a frame.
const SLEEP_FIRST: Duration = Duration::from_millis(1);

/// The scopes measured from workers asleep, each after a pause of `SLEEP_FIRST`.
const ASLEEP_SCOPES: usize = 1_000;

/// The scopes measured from workers awake, one after the other.
const AWAKE_SCOPES: usize = 5_000;

/// The percentiles printed.
const PERCENTILES: [usize; 4] = [10, 50, 90, 100];

/// Runs a scope of one job per thread of `jobs`, and returns when each job started, from the
/// start of the scope, sorted.
fn start_times(jobs: &JobSystem) -> Vec<Duration> {
    let threads = jobs.worker_count() + 1;
    let started = AtomicUsize::new(0);
    let times = Mutex::new(Vec::with_capacity(threads));
    let start = Instant::now();
    jobs.scope(|s| {
        let (started, times) = (&started, &times);
        for _ in 0..threads {
            s.spawn(move || {
                let time = start.elapsed();
                times.lock().expect("no job panics").push(time);
                started.fetch_add(1, Ordering::AcqRel);
                while started.load(Ordering::Acquire) < threads {
                    hint::spin_loop();
                }
            });
        }
    });
    let mut times = times.into_inner().expect("no job panics");
    times.sort_unstable();
    times
}

/// Measures `scopes` scopes on `jobs`, each after a pause of `pause`, and prints the percentiles
/// of when their first job, half of their jobs and all of them started.
fn measure(name: &str, jobs: &JobSystem, scopes: usize, pause: Duration) {
    let threads = jobs.worker_count() + 1;
    let mut first = Vec::with_capacity(scopes);
    let mut half = Vec::with_capacity(scopes);
    let mut all = Vec::with_capacity(scopes);
    for _ in 0..scopes {
        if !pause.is_zero() {
            thread::sleep(pause);
        }
        let times = start_times(jobs);
        first.push(times[0]);
        half.push(times[threads.div_ceil(2) - 1]);
        all.push(times[threads - 1]);
    }
    println!("wake/{name}: {threads} threads, {scopes} scopes, in µs");
    for (label, times) in [("first", first), ("half", half), ("all", all)] {
        print_percentiles(label, times);
    }
}

/// Prints the percentiles of `times`, in microseconds.
fn print_percentiles(label: &str, mut times: Vec<Duration>) {
    times.sort_unstable();
    let values: Vec<String> = PERCENTILES
        .iter()
        .map(|&percentile| {
            let time = times[(times.len() - 1) * percentile / 100];
            format!("p{percentile} {:>8.1}", time.as_secs_f64() * 1e6)
        })
        .collect();
    println!("  {label:<5} {}", values.join("  "));
}

fn main() {
    let jobs = JobSystem::new(JobConfig::default()).expect("the worker threads start");
    measure("asleep", &jobs, ASLEEP_SCOPES, SLEEP_FIRST);
    measure("awake", &jobs, AWAKE_SCOPES, Duration::ZERO);
}
