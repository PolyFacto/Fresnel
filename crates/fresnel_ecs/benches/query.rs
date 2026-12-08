//! Cost of iterating over entities with a query, per entity, at 10k and 100k entities, against the same loop
//! over plain vectors.
//!
//! ```text
//! cargo bench -p fresnel_ecs --bench query
//! ```
//!
//! Entities hold `(Position, Velocity)`. The world is built once per entity count; only the iterations are
//! measured.
//!
//! - `read 1 component (query)`: sums the `x_m` of every `Position`, through a `QueryState<&Position>`.
//! - `read 1 component (Vec, baseline)`: the same sum over a `Vec<Position>`.
//! - `update 2 components (query)`: moves every `Position` by its `Velocity` over one time step, through a
//!   `QueryState<(&mut Position, &Velocity)>`.
//! - `update 2 components (Vec, baseline)`: the same update over a `Vec<Position>` and a `Vec<Velocity>`.
//! - `update 2 components (query, 32 archetypes)`: the same update, with the entities spread evenly over 32
//!   archetypes by tag components: the cost of visiting many archetypes.
//! - `update 2 components (parallel query)`: the same update with `par_for_each_mut`, on a job system with one
//!   worker per logical CPU.

mod common;

use std::hint::black_box;

use common::{Position, Velocity, for_each_count, moving, populated_world};
use criterion::measurement::WallTime;
use criterion::{BenchmarkGroup, Criterion, criterion_group, criterion_main};
use fresnel_ecs::{Component, Entity, QueryState, World};
use fresnel_jobs::JobSystem;

/// Time step of the update, in seconds: one frame at 60 Hz.
const TIME_STEP_SECS: f32 = 1.0 / 60.0;
/// Rows per batch of the parallel update: a few microseconds of work for this light update.
const PARALLEL_BATCH_LEN: usize = 4_096;

/// A zero-sized tag: entities with different sets of tags live in different archetypes.
struct Tag<const BIT: u32>;
impl<const BIT: u32> Component for Tag<BIT> {}

/// Moves `position` by `velocity` over one time step.
fn advance(position: &mut Position, velocity: &Velocity) {
    position.x_m += velocity.x_m_per_s * TIME_STEP_SECS;
    position.y_m += velocity.y_m_per_s * TIME_STEP_SECS;
    position.z_m += velocity.z_m_per_s * TIME_STEP_SECS;
}

/// Gives the entity `index` of `entities` the tag `BIT` if that bit of its index is set.
fn tag_by_index<const BIT: u32>(world: &mut World, entities: &[Entity]) {
    for (index, &entity) in entities.iter().enumerate() {
        if index & (1 << BIT) != 0 {
            world
                .insert(entity, Tag::<BIT>)
                .expect("the entity is alive");
        }
    }
}

/// A world of `count` moving entities, spread evenly over 32 archetypes by five tags.
fn fragmented_world(count: usize) -> World {
    let (mut world, entities) = populated_world(count, moving);
    tag_by_index::<0>(&mut world, &entities);
    tag_by_index::<1>(&mut world, &entities);
    tag_by_index::<2>(&mut world, &entities);
    tag_by_index::<3>(&mut world, &entities);
    tag_by_index::<4>(&mut world, &entities);
    world
}

/// A world of `count` moving entities.
fn moving_world(count: usize) -> World {
    populated_world(count, moving).0
}

/// The components of `count` moving entities, in two plain vectors.
fn moving_vectors(count: usize) -> (Vec<Position>, Vec<Velocity>) {
    (0..count).map(moving).unzip()
}

/// Adds one benchmark per entity count, measuring `routine` on an input built once by `setup(count)`.
fn bench_iteration<I>(
    group: &mut BenchmarkGroup<'_, WallTime>,
    name: &str,
    setup: impl Fn(usize) -> I,
    mut routine: impl FnMut(&mut I),
) {
    for_each_count(group, name, |group, id, count| {
        let mut input = setup(count);
        group.bench_function(id, |bencher| bencher.iter(|| routine(&mut input)));
    });
}

/// The query of the update: positions moved by velocities.
type UpdateQuery = QueryState<(&'static mut Position, &'static Velocity)>;

/// `world`, and its update query.
fn with_update_query(mut world: World) -> (World, UpdateQuery) {
    let query = QueryState::new(&mut world);
    (world, query)
}

/// Moves every position of `world` by its velocity, in sequence.
fn update_in_sequence((world, query): &mut (World, UpdateQuery)) {
    for (position, velocity) in query.iter_mut(black_box(world)) {
        advance(position, velocity);
    }
}

fn read(group: &mut BenchmarkGroup<'_, WallTime>) {
    bench_iteration(
        group,
        "read 1 component (query)",
        |count| {
            let mut world = moving_world(count);
            let query = QueryState::<&Position>::new(&mut world);
            (world, query)
        },
        |(world, query)| {
            let sum: f32 = query
                .iter(black_box(world))
                .map(|position| position.x_m)
                .sum();
            black_box(sum);
        },
    );
    bench_iteration(
        group,
        "read 1 component (Vec, baseline)",
        |count| moving_vectors(count).0,
        |positions| {
            let sum: f32 = black_box(positions)
                .iter()
                .map(|position| position.x_m)
                .sum();
            black_box(sum);
        },
    );
}

fn update(group: &mut BenchmarkGroup<'_, WallTime>) {
    bench_iteration(
        group,
        "update 2 components (query)",
        |count| with_update_query(moving_world(count)),
        update_in_sequence,
    );
    bench_iteration(
        group,
        "update 2 components (Vec, baseline)",
        moving_vectors,
        |(positions, velocities)| {
            for (position, velocity) in black_box(positions).iter_mut().zip(black_box(&*velocities))
            {
                advance(position, velocity);
            }
        },
    );
    bench_iteration(
        group,
        "update 2 components (query, 32 archetypes)",
        |count| with_update_query(fragmented_world(count)),
        update_in_sequence,
    );
    let jobs = JobSystem::new().expect("the benchmark machine can create threads");
    bench_iteration(
        group,
        "update 2 components (parallel query)",
        |count| with_update_query(moving_world(count)),
        |(world, query)| {
            query.par_for_each_mut(
                black_box(world),
                &jobs,
                PARALLEL_BATCH_LEN,
                |(position, velocity)| {
                    advance(position, velocity);
                },
            );
        },
    );
}

fn query(criterion: &mut Criterion) {
    let mut group = criterion.benchmark_group("query");
    read(&mut group);
    update(&mut group);
    group.finish();
}

criterion_group!(benches, query);
criterion_main!(benches);
