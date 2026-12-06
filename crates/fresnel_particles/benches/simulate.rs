//! Measures a frame of the simulation of the particles, in worlds of growing numbers of particles
//! spread over a few emitters, half of them sorted from the back to the front: on one thread, then
//! on every core.
//!
//! Run with `cargo bench -p fresnel_particles`.

use std::time::Duration;

use criterion::measurement::WallTime;
use criterion::{BenchmarkGroup, BenchmarkId, Criterion, criterion_group, criterion_main};
use fresnel_assets::{AssetConfig, Assets, Handle, Image};
use fresnel_jobs::{JobConfig, JobSystem};
use fresnel_math::{IsoProjection, Vec2, Vec3, WorldPos};
use fresnel_particles::{Emitter, simulate_particles};
use fresnel_render::{Blend, Particles};

/// The numbers of particles measured, over every emitter.
const PARTICLE_COUNTS: [usize; 3] = [10_000, 100_000, 1_000_000];

/// The number of emitters the particles are spread over.
const EMITTERS: usize = 4;

/// The time of a frame: 60 frames per second.
const FRAME: Duration = Duration::from_micros(16_667);

/// How long the emitters run before they are measured, so that their particles are of every age,
/// as in a running game: longer than the longest lifetime.
const WARM_UP: Duration = Duration::from_millis(2_500);

/// The shortest and the longest a particle lives, in seconds. Each emitter emits as many
/// particles per second as it holds at most, so that it stays full: it emits as many as die.
const LIFETIME_S: (f32, f32) = (1.0, 2.0);

/// The projection of the frames, which sorts the particles blended by their opacity.
fn projection() -> IsoProjection {
    IsoProjection::new(Vec2::new(128.0, 64.0), 64.0)
}

/// The emitters of `count` particles in all, full: sparks added to the frame, falling, and smoke
/// blended by its opacity, rising and turning.
fn emitters(image: Handle<Image>, count: usize, jobs: &JobSystem) -> Vec<Emitter> {
    let per_emitter = u32::try_from(count / EMITTERS).unwrap();
    #[expect(
        clippy::cast_precision_loss,
        reason = "the counts measured fit in an f32"
    )]
    let rate = per_emitter as f32;
    let mut emitters: Vec<Emitter> = (0..EMITTERS)
        .map(|index| {
            #[expect(clippy::cast_precision_loss, reason = "a few emitters")]
            let position = WorldPos::new(index as f32 * 4.0, 0.0, 1.0);
            let emitter = Emitter::new(image)
                .with_seed(index as u64)
                .with_rate(rate)
                .with_max_particles(per_emitter)
                .with_position(position)
                .with_lifetime(LIFETIME_S.0, LIFETIME_S.1);
            if index % 2 == 0 {
                emitter
                    .with_blend(Blend::Additive)
                    .with_velocity(Vec3::new(0.0, 0.0, 3.0), Vec3::new(2.0, 2.0, 1.0))
                    .with_acceleration(Vec3::new(0.0, 0.0, -9.8))
                    .with_size(24.0, 4.0)
                    .with_color([4.0, 2.0, 0.6, 1.0], [2.0, 0.4, 0.1, 0.0])
            } else {
                emitter
                    .with_spawn_radius(0.5)
                    .with_velocity(Vec3::new(0.2, 0.0, 0.5), Vec3::splat(0.3))
                    .with_acceleration(Vec3::new(0.0, 0.0, 1.0))
                    .with_drag(0.8)
                    .with_spin(-1.0, 1.0)
                    .with_size(16.0, 64.0)
                    .with_color([0.5, 0.5, 0.5, 0.8], [0.3, 0.3, 0.3, 0.0])
            }
        })
        .collect();
    let mut particles = Particles::new();
    let mut time = Duration::ZERO;
    while time < WARM_UP {
        simulate_particles(
            &mut emitters[..],
            &mut particles,
            jobs,
            &projection(),
            FRAME,
        );
        time += FRAME;
    }
    emitters
}

/// Measures one frame of the simulation, for each number of particles, on one thread in the
/// group `simulate_one_thread`, and on every core in the group `simulate_all_threads`.
fn simulate(criterion: &mut Criterion) {
    let folder = tempfile::tempdir().unwrap();
    let asset_jobs = std::sync::Arc::new(JobSystem::new(JobConfig { worker_count: 0 }).unwrap());
    let mut assets = Assets::new(asset_jobs, AssetConfig::new(folder.path())).unwrap();
    let image = assets.load::<Image>("spark.png");
    for (name, config) in [
        ("simulate_one_thread", JobConfig { worker_count: 0 }),
        ("simulate_all_threads", JobConfig::default()),
    ] {
        let jobs = JobSystem::new(config).unwrap();
        let mut group = criterion.benchmark_group(name);
        for count in PARTICLE_COUNTS {
            measure(&mut group, &jobs, image, count);
        }
        group.finish();
    }
}

/// Measures one frame of the simulation of `count` particles on `jobs`.
fn measure(
    group: &mut BenchmarkGroup<'_, WallTime>,
    jobs: &JobSystem,
    image: Handle<Image>,
    count: usize,
) {
    let mut emitters = emitters(image, count, jobs);
    let mut particles = Particles::new();
    let projection = projection();
    group.bench_with_input(BenchmarkId::from_parameter(count), &count, |bench, _| {
        bench.iter(|| {
            simulate_particles(&mut emitters[..], &mut particles, jobs, &projection, FRAME);
        });
    });
}

criterion_group! {
    name = benches;
    // Few samples: a frame of a million particles is long enough to measure steadily, and the
    // whole benchmark stays within a minute or two.
    config = Criterion::default()
        .sample_size(20)
        .warm_up_time(Duration::from_secs(1))
        .measurement_time(Duration::from_secs(3));
    targets = simulate
}
criterion_main!(benches);
