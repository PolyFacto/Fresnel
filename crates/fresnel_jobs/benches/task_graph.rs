//! Cost of running a task graph, per task, against calling the same tasks in a loop.
//!
//! ```text
//! cargo bench -p fresnel_jobs --bench task_graph
//! ```
//!
//! Graphs of [`TASK_COUNT`] tasks doing almost nothing, so that the measure is the scheduling cost: `wide`
//! has no dependencies (all tasks may run in parallel), `chain` makes each task depend on the previous one
//! (no parallelism, every task waits for a hand-over). Divide by the task count for the cost per task.

use std::hint::black_box;
use std::sync::atomic::{AtomicU64, Ordering};

use criterion::{Criterion, criterion_group, criterion_main};
use fresnel_jobs::{JobSystem, TaskGraph, TaskId};

/// Tasks per graph: in the range of the systems of a frame, with margin.
const TASK_COUNT: usize = 1_000;

/// The work of one task: one atomic increment, shared by all tasks.
fn tick(counter: &AtomicU64) {
    counter.fetch_add(1, Ordering::Relaxed);
}

/// A graph of [`TASK_COUNT`] ticking tasks, each depending on the previous one if `is_chain`.
fn graph(counter: &AtomicU64, is_chain: bool) -> TaskGraph<'_> {
    let mut graph = TaskGraph::new();
    let mut previous: Option<TaskId> = None;
    for _ in 0..TASK_COUNT {
        let dependencies: &[TaskId] = match (is_chain, &previous) {
            (true, Some(previous)) => std::slice::from_ref(previous),
            _ => &[],
        };
        previous = Some(
            graph
                .add(|| tick(counter), dependencies)
                .expect("dependencies are in the graph"),
        );
    }
    graph
}

fn task_graph(criterion: &mut Criterion) {
    let jobs = JobSystem::new().expect("the benchmark machine can create threads");
    let counter = AtomicU64::new(0);
    let mut group = criterion.benchmark_group("task_graph (1000 tasks)");
    group.bench_function("sequential calls (baseline)", |bencher| {
        bencher.iter(|| (0..TASK_COUNT).for_each(|_| tick(black_box(&counter))));
    });
    let mut wide = graph(&counter, false);
    group.bench_function("wide", |bencher| bencher.iter(|| jobs.run(&mut wide)));
    let mut chain = graph(&counter, true);
    group.bench_function("chain", |bencher| bencher.iter(|| jobs.run(&mut chain)));
    group.finish();
}

criterion_group!(benches, task_graph);
criterion_main!(benches);
