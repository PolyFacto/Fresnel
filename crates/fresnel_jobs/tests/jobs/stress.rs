//! Heavy and mixed workloads: many jobs, deep nesting, every kind of wait inside every other.

use std::sync::atomic::{AtomicUsize, Ordering};

use fresnel_jobs::{JobSystem, TaskGraph};

use crate::common::{fibonacci, for_each_pool, parallel_fibonacci, scaled};

/// A frame-like workload: a graph whose tasks run parallel loops, scopes and joins, which wait on each
/// other from inside jobs. Returns the number of items processed.
fn mixed_frame(jobs: &JobSystem, items: &mut [usize]) -> usize {
    let processed = AtomicUsize::new(0);
    let n = scaled(12, 4) as u64;
    let (left, right) = items.split_at_mut(items.len() / 2);
    let mut graph = TaskGraph::new();
    let loop_task = graph
        .add(
            || {
                jobs.parallel_for_mut(left, 7, |_, batch| {
                    batch.iter_mut().for_each(|item| *item += 1);
                    processed.fetch_add(batch.len(), Ordering::Relaxed);
                });
            },
            &[],
        )
        .expect("no dependency");
    let scope_task = graph
        .add(
            || {
                jobs.scope(|scope| {
                    for chunk in right.chunks_mut(5) {
                        let processed = &processed;
                        scope.spawn(move |_| {
                            chunk.iter_mut().for_each(|item| *item += 1);
                            processed.fetch_add(chunk.len(), Ordering::Relaxed);
                        });
                    }
                });
            },
            &[],
        )
        .expect("no dependency");
    graph
        .add(
            || assert_eq!(parallel_fibonacci(jobs, n), fibonacci(n)),
            &[loop_task, scope_task],
        )
        .expect("dependencies are in the graph");
    jobs.run(&mut graph);
    drop(graph);
    processed.into_inner()
}

#[test]
fn mixed_workload_repeated_many_times() {
    let (len, frame_count) = (scaled(2_000, 60), scaled(50, 2));
    for_each_pool(|jobs| {
        let mut items = vec![0; len];
        for frame in 1..=frame_count {
            assert_eq!(mixed_frame(jobs, &mut items), len);
            assert!(items.iter().all(|&item| item == frame));
        }
    });
}

#[test]
fn deep_recursion_with_one_worker_does_not_deadlock() {
    // A single worker runs every job, waiting inside waits inside waits: only helping makes progress.
    let n = scaled(22, 7) as u64;
    let jobs = crate::common::pool(1);
    assert_eq!(parallel_fibonacci(&jobs, n), fibonacci(n));
}

#[test]
fn many_tiny_jobs() {
    let job_count = scaled(100_000, 500);
    for_each_pool(|jobs| {
        let count = AtomicUsize::new(0);
        jobs.scope(|scope| {
            for _ in 0..job_count {
                scope.spawn(|_| {
                    count.fetch_add(1, Ordering::Relaxed);
                });
            }
        });
        assert_eq!(count.into_inner(), job_count);
    });
}
