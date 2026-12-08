//! Speed-up of the schedule running systems in parallel, its fixed cost per run, and the cost of deferring
//! spawns through commands.
//!
//! ```text
//! cargo bench -p fresnel_ecs --bench schedule
//! ```
//!
//! - `8 heavy systems (1 worker)`: one stage of 8 systems, each updating its own component of 10,000 entities
//!   with a few sines per entity, on a job system with a single worker: the systems run one after the other.
//! - `8 heavy systems (all workers)`: the same schedule on a job system with one worker per logical CPU: the
//!   systems do not conflict, so they run in parallel.
//! - `64 empty systems`: one stage of 64 systems with no parameter, on every worker: the scheduler's fixed
//!   cost per run.
//! - `spawn 1,000 entities (commands)`: a system spawns 1,000 entities through `Commands`, applied at the end of
//!   its stage.
//! - `spawn 1,000 entities (World::spawn, baseline)`: the same spawns, straight into the world.

use std::hint::black_box;
use std::num::NonZeroUsize;

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use fresnel_ecs::{Commands, Component, Query, Schedule, World};
use fresnel_jobs::JobSystem;

/// Entities the heavy systems update.
const HEAVY_ENTITY_COUNT: usize = 10_000;
/// Sines per entity and per heavy system: enough work for a system to take a fraction of a millisecond.
const SINES_PER_ENTITY: usize = 8;
/// Systems of the fixed-cost benchmark.
const EMPTY_SYSTEM_COUNT: usize = 64;
/// Entities the spawn benchmarks spawn.
const SPAWN_COUNT: usize = 1_000;

/// A component only system `N` updates: systems of different `N` never conflict.
struct Work<const N: usize>(f32);
impl<const N: usize> Component for Work<N> {}

/// A heavy system: updates every `Work<N>`.
fn heavy<const N: usize>(mut work: Query<&mut Work<N>>) {
    for Work(value) in work.iter_mut() {
        for _ in 0..SINES_PER_ENTITY {
            *value = black_box(value.sin());
        }
    }
}

/// A world of entities holding every `Work`, and a schedule of the 8 heavy systems.
fn heavy_schedule() -> (World, Schedule) {
    let mut world = World::new();
    for index in 0..HEAVY_ENTITY_COUNT {
        let value = index as f32;
        world.spawn((
            Work::<0>(value),
            Work::<1>(value),
            Work::<2>(value),
            Work::<3>(value),
            Work::<4>(value),
            Work::<5>(value),
            Work::<6>(value),
            Work::<7>(value),
        ));
    }
    let mut schedule = Schedule::new();
    let stage = schedule.add_stage("bench.heavy");
    schedule.add_system(&mut world, stage, "bench.heavy_0", heavy::<0>);
    schedule.add_system(&mut world, stage, "bench.heavy_1", heavy::<1>);
    schedule.add_system(&mut world, stage, "bench.heavy_2", heavy::<2>);
    schedule.add_system(&mut world, stage, "bench.heavy_3", heavy::<3>);
    schedule.add_system(&mut world, stage, "bench.heavy_4", heavy::<4>);
    schedule.add_system(&mut world, stage, "bench.heavy_5", heavy::<5>);
    schedule.add_system(&mut world, stage, "bench.heavy_6", heavy::<6>);
    schedule.add_system(&mut world, stage, "bench.heavy_7", heavy::<7>);
    (world, schedule)
}

/// Runs `schedule` on `world`.
fn run(schedule: &mut Schedule, world: &mut World, jobs: &JobSystem) {
    schedule
        .run(black_box(world), jobs)
        .expect("the benchmarks' systems need no resource");
}

/// A world, and a schedule whose single system spawns [`SPAWN_COUNT`] entities through commands.
fn spawning_schedule() -> (World, Schedule) {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    let stage = schedule.add_stage("bench.spawning");
    schedule.add_system(
        &mut world,
        stage,
        "bench.spawn",
        |mut commands: Commands| {
            for index in 0..SPAWN_COUNT {
                commands.spawn((Work::<0>(index as f32),));
            }
        },
    );
    (world, schedule)
}

fn schedule(criterion: &mut Criterion) {
    let single = JobSystem::with_worker_count(NonZeroUsize::MIN)
        .expect("the benchmark machine can create threads");
    let jobs = JobSystem::new().expect("the benchmark machine can create threads");
    let mut group = criterion.benchmark_group("schedule");

    for (name, pool) in [
        ("8 heavy systems (1 worker)", &single),
        ("8 heavy systems (all workers)", &jobs),
    ] {
        let (mut world, mut schedule) = heavy_schedule();
        group.bench_function(name, |bencher| {
            bencher.iter(|| run(&mut schedule, &mut world, pool));
        });
    }

    let mut world = World::new();
    let mut empty = Schedule::new();
    let stage = empty.add_stage("bench.empty");
    for _ in 0..EMPTY_SYSTEM_COUNT {
        empty.add_system(&mut world, stage, "bench.empty", || {});
    }
    group.bench_function("64 empty systems", |bencher| {
        bencher.iter(|| run(&mut empty, &mut world, &jobs));
    });

    group.bench_function("spawn 1,000 entities (commands)", |bencher| {
        bencher.iter_batched_ref(
            spawning_schedule,
            |(world, schedule)| run(schedule, world, &jobs),
            BatchSize::LargeInput,
        );
    });
    group.bench_function("spawn 1,000 entities (World::spawn, baseline)", |bencher| {
        bencher.iter_batched_ref(
            World::new,
            |world| {
                for index in 0..SPAWN_COUNT {
                    black_box(&mut *world).spawn((Work::<0>(index as f32),));
                }
            },
            BatchSize::LargeInput,
        );
    });
    group.finish();
}

criterion_group!(benches, schedule);
criterion_main!(benches);
