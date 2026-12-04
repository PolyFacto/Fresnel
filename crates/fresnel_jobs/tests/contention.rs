//! Stress tests: many threads spawn and steal jobs at the same time, and every job runs once.

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use common::job_system;
use fresnel_jobs::Scope;

const WORKER_COUNT: usize = 8;
/// Smaller trees under Miri, which runs code thousands of times slower.
const FAN_OUT: usize = if cfg!(miri) { 3 } else { 8 };
const DEPTH: u32 = if cfg!(miri) { 3 } else { 5 };
const CALLER_COUNT: usize = 4;

/// Number of jobs in a tree of `DEPTH` levels below its root.
fn tree_size() -> usize {
    (1..=DEPTH).map(|level| FAN_OUT.pow(level)).sum()
}

/// Spawns `FAN_OUT` jobs, each spawning `FAN_OUT` more, down to `depth` levels. Each job
/// increments its own counter, numbered from `first`.
fn spawn_tree<'scope>(
    s: &'scope Scope<'scope, '_>,
    counters: &'scope [AtomicUsize],
    first: usize,
    depth: u32,
) {
    if depth == 0 {
        return;
    }
    let subtree = (1..depth).map(|level| FAN_OUT.pow(level)).sum::<usize>() + 1;
    for child in 0..FAN_OUT {
        let index = first + child * subtree;
        s.spawn(move || {
            counters[index].fetch_add(1, Ordering::Relaxed);
            spawn_tree(s, counters, index + 1, depth - 1);
        });
    }
}

fn assert_each_ran_once(counters: &[AtomicUsize]) {
    for (index, counter) in counters.iter().enumerate() {
        assert_eq!(counter.load(Ordering::Relaxed), 1, "job {index}");
    }
}

#[test]
fn every_job_of_a_deep_tree_runs_once() {
    let jobs = job_system(WORKER_COUNT);
    let counters: Vec<AtomicUsize> = (0..tree_size()).map(|_| AtomicUsize::new(0)).collect();
    jobs.scope(|s| spawn_tree(s, &counters, 0, DEPTH));
    assert_each_ran_once(&counters);
}

#[test]
fn every_job_runs_once_with_several_callers() {
    let jobs = job_system(WORKER_COUNT);
    let counters: Vec<AtomicUsize> = (0..tree_size() * CALLER_COUNT)
        .map(|_| AtomicUsize::new(0))
        .collect();
    thread::scope(|threads| {
        for caller in 0..CALLER_COUNT {
            let (jobs, counters) = (&jobs, &counters);
            threads.spawn(move || {
                jobs.scope(|s| spawn_tree(s, counters, caller * tree_size(), DEPTH));
            });
        }
    });
    assert_each_ran_once(&counters);
}
