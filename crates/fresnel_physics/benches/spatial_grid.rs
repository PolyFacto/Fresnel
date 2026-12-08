//! Time of a spatial grid rebuild, on one worker and on every worker.
//!
//! ```text
//! cargo bench -p fresnel_physics --bench spatial_grid
//! ```
//!
//! Points spread at random over a square at one point per square meter, in cells of one meter: the density of
//! the stress scene's horde (`docs/performance.md`), at 10,000 and 100,000 points.
//!
//! - `1 worker/<points>`: on a job system with a single worker, everything runs in sequence.
//! - `all workers/<points>`: on a job system with one worker per logical CPU.
//!
//! Criterion also reports the throughput, in points bucketed per second.

use std::hint::black_box;
use std::num::NonZeroUsize;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use fresnel_core::Rng;
use fresnel_jobs::JobSystem;
use fresnel_physics::{GroundPoint, SpatialGrid};

/// Numbers of points: the scale of the games targeted, then ten times more.
const POINT_COUNTS: [u32; 2] = [10_000, 100_000];
/// Points per square meter.
const POINTS_PER_SQUARE_M: f32 = 1.0;
/// Side of a cell, in meters.
const CELL_SIDE_M: f32 = 1.0;
/// Seed of the points: the same in every run, so that runs compare.
const SEED: u64 = 0x6121D;

/// `count` points at random in a square of side `side_m`.
fn random_points(count: u32, side_m: f32) -> Vec<GroundPoint> {
    let mut rng = Rng::new(SEED, 0);
    (0..count)
        .map(|_| GroundPoint {
            x_m: rng.range_f32(0.0..side_m),
            y_m: rng.range_f32(0.0..side_m),
        })
        .collect()
}

fn rebuild(criterion: &mut Criterion) {
    let single = JobSystem::with_worker_count(NonZeroUsize::MIN)
        .expect("the benchmark machine can create threads");
    let every = JobSystem::new().expect("the benchmark machine can create threads");
    let mut group = criterion.benchmark_group("grid rebuild");
    for point_count in POINT_COUNTS {
        group.throughput(Throughput::Elements(u64::from(point_count)));
        let side_m = (point_count as f32 / POINTS_PER_SQUARE_M).sqrt();
        let points = random_points(point_count, side_m);
        let corner = GroundPoint::default();
        let far_corner = GroundPoint {
            x_m: side_m,
            y_m: side_m,
        };
        for (workers, jobs) in [("1 worker", &single), ("all workers", &every)] {
            let mut grid = SpatialGrid::new(corner, far_corner, CELL_SIDE_M);
            group.bench_function(BenchmarkId::new(workers, point_count), |bencher| {
                bencher.iter(|| black_box(&mut grid).rebuild(jobs, black_box(&points)));
            });
        }
    }
    group.finish();
}

criterion_group!(benches, rebuild);
criterion_main!(benches);
