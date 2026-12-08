//! Fixed cost of `join`: from a thread outside the pool, inside a job, and in a recursive split.
//!
//! ```text
//! cargo bench -p fresnel_jobs --bench join
//! ```
//!
//! - `external join (empty closures)`: a thread outside the pool hands one job to the pool and blocks until it
//!   is done, as the main loop does once per parallel phase.
//! - `nested join (empty closures)`: [`JOINS_PER_ITERATION`] joins from inside a job, the cost a recursive split
//!   pays per level; divide by the count for the cost of one. With every worker idle, each queued half is
//!   stolen at once and handed back across cores: the worst case. The `1 worker` variant has no thief: the
//!   cost of a join whose second half is taken back, as when every worker is busy.
//! - `recursive sum`: a sum split in halves down to [`LEAF_LEN`] items, against the same recursion run
//!   sequentially: the speed-up a fine-grained split keeps after scheduling costs.

use std::hint::black_box;
use std::num::NonZeroUsize;

use criterion::{Criterion, criterion_group, criterion_main};
use fresnel_jobs::JobSystem;

/// Joins measured per iteration in the nested case.
const JOINS_PER_ITERATION: u32 = 1_000;
/// Items summed by the recursive cases.
const SUM_LEN: usize = 1 << 20;
/// Items below which the recursive sum stops splitting.
const LEAF_LEN: usize = 1 << 12;

fn sequential_sum(items: &[u64]) -> u64 {
    if items.len() <= LEAF_LEN {
        return items.iter().sum();
    }
    let (left, right) = items.split_at(items.len() / 2);
    sequential_sum(left) + sequential_sum(right)
}

fn parallel_sum(jobs: &JobSystem, items: &[u64]) -> u64 {
    if items.len() <= LEAF_LEN {
        return items.iter().sum();
    }
    let (left, right) = items.split_at(items.len() / 2);
    let (left_sum, right_sum) =
        jobs.join(|| parallel_sum(jobs, left), || parallel_sum(jobs, right));
    left_sum + right_sum
}

/// [`JOINS_PER_ITERATION`] joins of empty closures, from inside a job of `jobs`.
fn nested_joins(jobs: &JobSystem) {
    jobs.join(
        || {
            for _ in 0..JOINS_PER_ITERATION {
                jobs.join(|| black_box(1), || black_box(2));
            }
        },
        || (),
    );
}

fn join(criterion: &mut Criterion) {
    let jobs = JobSystem::new().expect("the benchmark machine can create threads");
    let mut group = criterion.benchmark_group("join");
    group.bench_function("external join (empty closures)", |bencher| {
        bencher.iter(|| jobs.join(|| black_box(1), || black_box(2)));
    });
    group.bench_function("nested join (empty closures)", |bencher| {
        bencher.iter(|| nested_joins(&jobs));
    });
    let single_worker = JobSystem::with_worker_count(NonZeroUsize::MIN)
        .expect("the benchmark machine can create threads");
    group.bench_function("nested join (empty closures, 1 worker)", |bencher| {
        bencher.iter(|| nested_joins(&single_worker));
    });
    let items: Vec<u64> = (0..SUM_LEN as u64).collect();
    group.bench_function("recursive sum (sequential baseline)", |bencher| {
        bencher.iter(|| sequential_sum(black_box(&items)));
    });
    group.bench_function("recursive sum (join)", |bencher| {
        bencher.iter(|| parallel_sum(&jobs, black_box(&items)));
    });
    group.finish();
}

criterion_group!(benches, join);
criterion_main!(benches);
