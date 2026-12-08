//! Creating and dropping pools, and using them from several threads.

use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use fresnel_jobs::JobSystem;

use crate::common::{fibonacci, for_each_pool, parallel_fibonacci, pool, scaled};

#[test]
fn default_pool_has_a_worker_per_cpu() {
    let jobs = JobSystem::new().expect("the test machine can create threads");
    let cpu_count = thread::available_parallelism().map_or(1, NonZeroUsize::get);
    assert_eq!(jobs.worker_count(), cpu_count);
}

#[test]
fn pool_has_the_requested_worker_count() {
    assert_eq!(pool(3).worker_count(), 3);
}

#[test]
fn jobs_run_on_named_workers() {
    for_each_pool(|jobs| {
        let name = jobs
            .join(|| thread::current().name().map(ToString::to_string), || ())
            .0;
        let name = name.expect("workers are named");
        assert!(
            name.starts_with("fresnel-worker-"),
            "unexpected name {name}"
        );
    });
}

#[test]
fn pools_are_created_and_dropped_repeatedly() {
    for _ in 0..scaled(50, 3) {
        let jobs = pool(4);
        assert_eq!(jobs.join(|| 1, || 2), (1, 2));
    }
}

#[test]
fn unused_pool_drops_cleanly() {
    drop(pool(4));
}

/// Several external threads share one pool at the same time, each blocking on its own work.
#[test]
fn external_threads_share_a_pool() {
    let (thread_count, n) = (4, scaled(15, 5) as u64);
    for_each_pool(|jobs| {
        thread::scope(|threads| {
            for _ in 0..thread_count {
                threads.spawn(|| assert_eq!(parallel_fibonacci(jobs, n), fibonacci(n)));
            }
        });
    });
}

/// More external threads than the injector has slots: submitters wait for free slots without losing work.
#[test]
#[cfg_attr(miri, ignore = "too many threads for Miri")]
fn many_external_threads_share_a_pool() {
    let thread_count = 100;
    let jobs = pool(2);
    let count = AtomicUsize::new(0);
    thread::scope(|threads| {
        for _ in 0..thread_count {
            threads.spawn(|| {
                jobs.join(
                    || count.fetch_add(1, Ordering::Relaxed),
                    || count.fetch_add(1, Ordering::Relaxed),
                );
            });
        }
    });
    assert_eq!(count.into_inner(), thread_count * 2);
}

/// A job of one pool can use another pool: it blocks like any external thread.
#[test]
fn a_job_can_use_another_pool() {
    let (outer, inner) = (pool(2), pool(2));
    let n = scaled(12, 4) as u64;
    let results = outer.join(
        || parallel_fibonacci(&inner, n),
        || parallel_fibonacci(&inner, n),
    );
    assert_eq!(results, (fibonacci(n), fibonacci(n)));
}
