//! The measurement loop of the benchmarks that consume their input: each run gets a freshly built one.

use criterion::BatchSize;
use criterion::BenchmarkGroup;
use criterion::measurement::WallTime;

use crate::common::for_each_count;

/// Adds one benchmark per entity count to `group`, named `name/<count>`, reporting throughput per
/// entity. Each run measures `routine(input, count)` on an `input` built by `setup(count)`; building and
/// dropping the input are not measured.
pub fn bench_per_count<I>(
    group: &mut BenchmarkGroup<'_, WallTime>,
    name: &str,
    setup: impl Fn(usize) -> I,
    routine: impl Fn(&mut I, usize),
) {
    for_each_count(group, name, |group, id, count| {
        group.bench_with_input(id, &count, |bencher, &count| {
            bencher.iter_batched_ref(
                || setup(count),
                |input| routine(input, count),
                BatchSize::LargeInput,
            );
        });
    });
}
