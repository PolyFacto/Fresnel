//! Cost of adding and taking away a component, per entity, at 10k and 100k entities.
//!
//! ```text
//! cargo bench -p fresnel_ecs --bench insert_remove
//! ```
//!
//! Building the world before a run and dropping it after are not measured.
//!
//! - `insert (moves archetype)`: adds `Health` to entities that have `(Position, Velocity)`: each one moves to the
//!   `(Position, Velocity, Health)` archetype.
//! - `remove (moves archetype)`: takes `Health` away from entities that have `(Position, Velocity, Health)`: each
//!   one moves back to `(Position, Velocity)`.
//! - `insert (replace, baseline)`: inserts `Health` on entities that already have one: the value is replaced in
//!   place, nothing moves. The difference with the first case is the cost of the archetype move.

mod common;
mod fresh_input;

use std::hint::black_box;

use common::{Position, Velocity, moving, populated_world};
use criterion::{Criterion, criterion_group, criterion_main};
use fresh_input::bench_per_count;
use fresnel_ecs::{Entity, World};

/// Health given to every entity, in hit points.
const FULL_HEALTH_HP: u32 = 100;

/// How much damage an entity can still take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Health {
    hit_points: u32,
}

impl fresnel_ecs::Component for Health {}

/// The health of an undamaged entity.
fn full_health() -> Health {
    Health {
        hit_points: FULL_HEALTH_HP,
    }
}

/// The components of the `index`-th moving entity that has health.
fn moving_with_health(index: usize) -> (Position, Velocity, Health) {
    let (position, velocity) = moving(index);
    (position, velocity, full_health())
}

/// Inserts `Health` on every entity of `entities`.
fn insert_health(world: &mut World, entities: &[Entity]) {
    for &entity in entities {
        let replaced = world
            .insert(black_box(entity), black_box(full_health()))
            .expect("every entity stays alive");
        black_box(replaced);
    }
}

/// Removes `Health` from every entity of `entities`.
fn remove_health(world: &mut World, entities: &[Entity]) {
    for &entity in entities {
        let removed = world
            .remove::<Health>(black_box(entity))
            .expect("every entity stays alive");
        black_box(removed);
    }
}

fn insert_remove(criterion: &mut Criterion) {
    let mut group = criterion.benchmark_group("insert_remove");
    bench_per_count(
        &mut group,
        "insert (moves archetype)",
        |count| populated_world(count, moving),
        |(world, entities), _| insert_health(world, entities),
    );
    bench_per_count(
        &mut group,
        "remove (moves archetype)",
        |count| populated_world(count, moving_with_health),
        |(world, entities), _| remove_health(world, entities),
    );
    bench_per_count(
        &mut group,
        "insert (replace, baseline)",
        |count| populated_world(count, moving_with_health),
        |(world, entities), _| insert_health(world, entities),
    );
    group.finish();
}

criterion_group!(benches, insert_remove);
criterion_main!(benches);
