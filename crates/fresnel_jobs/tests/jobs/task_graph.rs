//! `TaskGraph` and `JobSystem::run`, `DependencyGraph` and `JobSystem::run_graph`.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use fresnel_jobs::{DependencyGraph, Error, TaskGraph, TaskId};

use crate::common::{for_each_pool, panic_message, pool, scaled};

/// Records when each task finishes, to check that tasks start after their dependencies.
struct Timeline {
    /// For each task, its rank in finishing order (starting at 1), or 0 while unfinished.
    finished_rank: Vec<AtomicUsize>,
    next_rank: AtomicUsize,
    has_violation: AtomicBool,
}

impl Timeline {
    fn new(task_count: usize) -> Self {
        Self {
            finished_rank: (0..task_count).map(|_| AtomicUsize::new(0)).collect(),
            next_rank: AtomicUsize::new(1),
            has_violation: AtomicBool::new(false),
        }
    }

    /// Body of task `index`: checks that its dependencies have finished, then records its own finish.
    fn run_task(&self, index: usize, dependencies: &[usize]) {
        if dependencies
            .iter()
            .any(|&dependency| self.finished_rank[dependency].load(Ordering::SeqCst) == 0)
        {
            self.has_violation.store(true, Ordering::SeqCst);
        }
        let rank = self.next_rank.fetch_add(1, Ordering::SeqCst);
        self.finished_rank[index].store(rank, Ordering::SeqCst);
    }

    /// Clears the timeline for another run.
    fn reset(&self) {
        self.finished_rank
            .iter()
            .for_each(|rank| rank.store(0, Ordering::SeqCst));
        self.next_rank.store(1, Ordering::SeqCst);
    }
}

/// Dependencies of task `index` in [`layered_graph`]: up to three earlier tasks, at varied distances.
fn dependencies_of(index: usize) -> Vec<usize> {
    let mut dependencies: Vec<usize> = [index / 2, index.saturating_sub(1), index * 2 / 3]
        .into_iter()
        .filter(|&dependency| dependency < index)
        .collect();
    dependencies.dedup();
    dependencies
}

/// Adds `node_count` nodes with [`dependencies_of`] through `add`, called with each node's index and the ids
/// of its dependencies.
fn add_layered(node_count: usize, mut add: impl FnMut(usize, &[TaskId]) -> Result<TaskId, Error>) {
    let mut ids: Vec<TaskId> = Vec::new();
    for index in 0..node_count {
        let dependency_ids: Vec<TaskId> = dependencies_of(index)
            .iter()
            .map(|&dependency| ids[dependency])
            .collect();
        ids.push(add(index, &dependency_ids).expect("dependencies are earlier nodes of the graph"));
    }
}

/// A graph of `task_count` tasks with [`dependencies_of`], recording into `timeline`.
fn layered_graph<'a>(task_count: usize, timeline: &'a Timeline) -> TaskGraph<'a> {
    let mut graph = TaskGraph::new();
    add_layered(task_count, |index, dependency_ids| {
        let dependencies = dependencies_of(index);
        graph.add(
            move || timeline.run_task(index, &dependencies),
            dependency_ids,
        )
    });
    graph
}

#[test]
fn tasks_run_after_their_dependencies() {
    let task_count = scaled(200, 20);
    for_each_pool(|jobs| {
        let timeline = Timeline::new(task_count);
        let mut graph = layered_graph(task_count, &timeline);
        jobs.run(&mut graph);
        drop(graph);
        assert!(!timeline.has_violation.load(Ordering::SeqCst));
        assert!(
            timeline
                .finished_rank
                .iter()
                .all(|rank| rank.load(Ordering::SeqCst) > 0)
        );
    });
}

#[test]
fn graph_runs_again_in_dependency_order() {
    let (task_count, run_count) = (scaled(100, 10), scaled(20, 3));
    for_each_pool(|jobs| {
        let timeline = Timeline::new(task_count);
        let mut graph = layered_graph(task_count, &timeline);
        for _ in 0..run_count {
            timeline.reset();
            jobs.run(&mut graph);
            assert!(
                timeline
                    .finished_rank
                    .iter()
                    .all(|rank| rank.load(Ordering::SeqCst) > 0)
            );
        }
        drop(graph);
        assert!(!timeline.has_violation.load(Ordering::SeqCst));
    });
}

#[test]
fn tasks_keep_their_state_between_runs() {
    for_each_pool(|jobs| {
        let mut calls = 0;
        let mut graph = TaskGraph::new();
        graph.add(|| calls += 1, &[]).expect("no dependency");
        for _ in 0..3 {
            jobs.run(&mut graph);
        }
        drop(graph);
        assert_eq!(calls, 3);
    });
}

#[test]
fn empty_graph_runs() {
    for_each_pool(|jobs| jobs.run(&mut TaskGraph::new()));
}

#[test]
fn dependency_from_another_graph_is_rejected() {
    let mut other = TaskGraph::new();
    let foreign = [(); 3].map(|()| other.add(|| (), &[]).expect("no dependency"))[2];
    let mut graph = TaskGraph::new();
    graph.add(|| (), &[]).expect("no dependency");
    let error = graph
        .add(|| (), &[foreign])
        .expect_err("task 2 does not exist in this graph");
    assert!(matches!(error, Error::UnknownDependency { dependency } if dependency == foreign));
    // The graph is unchanged: the next task gets the next id, and the graph still runs.
    let next = graph.add(|| (), &[]).expect("no dependency");
    assert_ne!(next, foreign);
    pool(2).run(&mut graph);
}

#[test]
fn panic_skips_unstarted_tasks_and_graph_stays_usable() {
    for_each_pool(|jobs| {
        let should_fail = AtomicBool::new(true);
        let after_count = AtomicUsize::new(0);
        let mut graph = TaskGraph::new();
        let first = graph
            .add(
                || assert!(!should_fail.load(Ordering::SeqCst), "task failed"),
                &[],
            )
            .expect("no dependency");
        graph
            .add(
                || {
                    after_count.fetch_add(1, Ordering::SeqCst);
                },
                &[first],
            )
            .expect("dependency is in the graph");

        let message = panic_message(|| jobs.run(&mut graph));
        assert!(
            message.contains("task failed"),
            "unexpected message: {message}"
        );
        assert_eq!(
            after_count.load(Ordering::SeqCst),
            0,
            "dependents of a failed task are skipped"
        );

        should_fail.store(false, Ordering::SeqCst);
        jobs.run(&mut graph);
        assert_eq!(after_count.load(Ordering::SeqCst), 1);
    });
}

#[test]
fn tasks_can_run_parallel_loops() {
    let len = scaled(1_000, 50);
    for_each_pool(|jobs| {
        let mut left = vec![1_usize; len];
        let mut right = vec![2_usize; len];
        let mut graph = TaskGraph::new();
        graph
            .add(
                || {
                    jobs.parallel_for_mut(&mut left, 8, |_, batch| {
                        batch.iter_mut().for_each(|item| *item *= 3)
                    })
                },
                &[],
            )
            .expect("no dependency");
        graph
            .add(
                || {
                    jobs.parallel_for_mut(&mut right, 8, |_, batch| {
                        batch.iter_mut().for_each(|item| *item *= 5)
                    })
                },
                &[],
            )
            .expect("no dependency");
        jobs.run(&mut graph);
        drop(graph);
        assert!(left.iter().all(|&item| item == 3));
        assert!(right.iter().all(|&item| item == 10));
    });
}

/// A dependency graph whose value `index` is `index`, with [`dependencies_of`].
fn layered_dependency_graph(node_count: usize) -> DependencyGraph<usize> {
    let mut graph = DependencyGraph::new();
    add_layered(node_count, |index, dependency_ids| {
        graph.add(index, dependency_ids)
    });
    graph
}

#[test]
fn dependency_graph_visits_each_value_once_after_its_dependencies() {
    let (node_count, run_count) = (scaled(200, 20), scaled(10, 2));
    for_each_pool(|jobs| {
        let mut graph = layered_dependency_graph(node_count);
        let timeline = Timeline::new(node_count);
        for _ in 0..run_count {
            timeline.reset();
            // Borrowed for this run only: the graph outlives it.
            let run_timeline = &timeline;
            jobs.run_graph(&mut graph, |index| {
                run_timeline.run_task(*index, &dependencies_of(*index));
            });
            assert!(
                timeline
                    .finished_rank
                    .iter()
                    .all(|rank| rank.load(Ordering::SeqCst) > 0)
            );
        }
        assert!(!timeline.has_violation.load(Ordering::SeqCst));
    });
}

#[test]
fn dependency_graph_values_are_mutable_and_kept_in_order() {
    let node_count = scaled(100, 10);
    for_each_pool(|jobs| {
        let mut graph = layered_dependency_graph(node_count);
        jobs.run_graph(&mut graph, |value| *value *= 2);
        graph.iter_mut().for_each(|value| *value += 1);
        let expected: Vec<usize> = (0..node_count).map(|index| index * 2 + 1).collect();
        assert!(graph.iter().copied().eq(expected.iter().copied()));
        assert!(graph.into_values().eq(expected));
    });
}

#[test]
fn dependency_graph_panic_skips_unvisited_values() {
    for_each_pool(|jobs| {
        let mut graph = DependencyGraph::new();
        let first = graph.add(0_u32, &[]).expect("no dependency");
        graph
            .add(1_u32, &[first])
            .expect("dependency is in the graph");
        let visited = AtomicUsize::new(0);
        let message = panic_message(|| {
            jobs.run_graph(&mut graph, |value| {
                visited.fetch_add(1, Ordering::SeqCst);
                assert_ne!(*value, 0, "value failed");
            });
        });
        assert!(
            message.contains("value failed"),
            "unexpected message: {message}"
        );
        assert_eq!(visited.load(Ordering::SeqCst), 1);
    });
}
