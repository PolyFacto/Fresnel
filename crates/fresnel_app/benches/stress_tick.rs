//! Time of one tick of the stress scene: the reference workload of the simulation side of the engine (ECS,
//! schedule, job system), at 10,000 and 100,000 enemies, on one worker and on every worker.
//!
//! ```text
//! cargo bench -p fresnel_app --bench stress_tick
//! ```
//!
//! The scene (`examples/stress_scene/horde.rs`) is a horde of enemies wandering an arena, chasing a hero when
//! close, keeping away from their neighbours through a spatial grid, dying in the hero's aura and respawning.
//! Each benchmark builds it once, lets it settle for its warm-up ticks, then measures ticks one after the other:
//! the cost of a tick stays about the same from one to the next. Its density stays the same at any size, so the
//! work per enemy does too.
//!
//! - `1 worker/<enemies>`: on a job system with a single worker, everything runs in sequence.
//! - `all workers/<enemies>`: on a job system with one worker per logical CPU.
//!
//! Criterion also reports the throughput, in enemies simulated per second.
//!
//! The breakdown of a tick per system comes from the `stress_scene` demo (`docs/performance.md`).

#[path = "../examples/stress_scene/horde.rs"]
mod horde;

use std::hint::black_box;
use std::num::NonZeroUsize;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use fresnel_jobs::JobSystem;

/// Sizes of the horde: the scale of the games targeted, then ten times more.
const ENEMY_COUNTS: [u32; 2] = [10_000, 100_000];
/// Seed of the scene: the same in every run, so that runs compare.
const SEED: u64 = 0x5EED;

fn stress_tick(criterion: &mut Criterion) {
    let single = JobSystem::with_worker_count(NonZeroUsize::MIN)
        .expect("the benchmark machine can create threads");
    let every = JobSystem::new().expect("the benchmark machine can create threads");
    let mut group = criterion.benchmark_group("stress tick");
    for enemy_count in ENEMY_COUNTS {
        group.throughput(Throughput::Elements(u64::from(enemy_count)));
        for (workers, jobs) in [("1 worker", &single), ("all workers", &every)] {
            let mut app = horde::app(SEED, enemy_count);
            app.run_ticks(horde::WARMUP_TICKS, jobs)
                .expect("the scene's app holds its resources");
            group.bench_function(BenchmarkId::new(workers, enemy_count), |bencher| {
                bencher.iter(|| {
                    black_box(&mut app)
                        .run_ticks(1, jobs)
                        .expect("the scene's app holds its resources");
                });
            });
        }
    }
    group.finish();
}

criterion_group!(benches, stress_tick);
criterion_main!(benches);
