//! Speed-up of `parallel_for_mut` over a single-threaded loop doing the same work.
//!
//! ```text
//! cargo bench -p fresnel_jobs --bench parallel_for
//! ```
//!
//! Two workloads over a slice of particles: a light one (a few additions per item, limited by memory
//! bandwidth) and a heavy one (trigonometry per item, limited by computation). Each compares the sequential
//! baseline with the pool's loop; the pool uses every logical CPU.

use std::hint::black_box;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use fresnel_jobs::JobSystem;

/// Particles in the light workload: a scene's worth of moving entities.
const LIGHT_ITEM_COUNT: usize = 1_000_000;
/// Particles in the heavy workload.
const HEAVY_ITEM_COUNT: usize = 100_000;
/// Items per batch: a few microseconds of work, well above the cost of scheduling a batch.
const BATCH_LEN: usize = 4_096;
/// Simulation step applied to each particle, in seconds (one frame at 60 FPS).
const TIME_STEP_SECS: f32 = 1.0 / 60.0;
/// Sub-steps of the heavy workload's per-item computation.
const HEAVY_ITERATIONS: u32 = 16;
/// Velocity of every particle at the start, in meters per second.
const INITIAL_VELOCITY: [f32; 3] = [1.0, 0.5, 0.25];

struct Particle {
    position: [f32; 3],
    velocity: [f32; 3],
}

/// Moves a particle by its velocity.
fn integrate(particle: &mut Particle) {
    for axis in 0..3 {
        particle.position[axis] += particle.velocity[axis] * TIME_STEP_SECS;
    }
}

/// Spins a particle's velocity around the vertical axis in many small steps.
fn swirl(particle: &mut Particle) {
    for _ in 0..HEAVY_ITERATIONS {
        let angle = particle.position[2] * TIME_STEP_SECS;
        let (sin, cos) = angle.sin_cos();
        let [x, y, z] = particle.velocity;
        particle.velocity = [x * cos - y * sin, x * sin + y * cos, z];
    }
    integrate(particle);
}

fn particles(count: usize) -> Vec<Particle> {
    (0..count)
        .map(|index| {
            let value = index as f32;
            Particle {
                position: [value, -value, value * 0.5],
                velocity: INITIAL_VELOCITY,
            }
        })
        .collect()
}

/// Compares the sequential loop with `parallel_for_mut` for `update` over `item_count` particles.
fn compare(
    criterion: &mut Criterion,
    jobs: &JobSystem,
    group_name: &str,
    item_count: usize,
    update: fn(&mut Particle),
) {
    let mut group = criterion.benchmark_group(group_name);
    let mut items = particles(item_count);
    group.bench_function("sequential (baseline)", |bencher| {
        bencher.iter(|| black_box(&mut items).iter_mut().for_each(update));
    });
    let parallel_name = BenchmarkId::new(
        "parallel_for_mut",
        format!("{} workers", jobs.worker_count()),
    );
    group.bench_function(parallel_name, |bencher| {
        bencher.iter(|| {
            jobs.parallel_for_mut(black_box(&mut items), BATCH_LEN, |_, batch| {
                batch.iter_mut().for_each(update);
            });
        });
    });
    group.finish();
}

fn parallel_for(criterion: &mut Criterion) {
    let jobs = JobSystem::new().expect("the benchmark machine can create threads");
    compare(
        criterion,
        &jobs,
        "parallel_for (light work, 1M items)",
        LIGHT_ITEM_COUNT,
        integrate,
    );
    compare(
        criterion,
        &jobs,
        "parallel_for (heavy work, 100k items)",
        HEAVY_ITEM_COUNT,
        swirl,
    );
}

criterion_group!(benches, parallel_for);
criterion_main!(benches);
