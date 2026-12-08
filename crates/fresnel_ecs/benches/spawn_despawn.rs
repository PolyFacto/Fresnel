//! Cost of creating and destroying entities, per entity, at 10k and 100k entities.
//!
//! ```text
//! cargo bench -p fresnel_ecs --bench spawn_despawn
//! ```
//!
//! Every entity holds a `(Position, Velocity)` bundle. Building the world before a run and dropping it after are
//! not measured.
//!
//! - `spawn (fresh world)`: spawns into an empty world, whose tables and allocator grow as they fill.
//! - `spawn (reused slots)`: spawns into a world whose entities were all despawned: every handle comes from the
//!   free list, and the table already has the capacity.
//! - `despawn (spawn order)`: despawns every entity in the order they were spawned; each despawn moves the
//!   table's last row into the freed one.

mod common;
mod fresh_input;

use std::hint::black_box;

use common::{moving, populated_world};
use criterion::{Criterion, criterion_group, criterion_main};
use fresh_input::bench_per_count;
use fresnel_ecs::{Entity, World};

/// Spawns `count` moving entities into `world`.
fn spawn_moving(world: &mut World, count: usize) {
    for index in 0..count {
        black_box(world.spawn(black_box(moving(index))));
    }
}

/// Despawns every entity of `entities`, in order.
fn despawn_all(world: &mut World, entities: &[Entity]) {
    for &entity in entities {
        world
            .despawn(black_box(entity))
            .expect("each entity is alive until despawned once");
    }
}

/// A world that held `count` moving entities, all despawned since.
fn emptied_world(count: usize) -> World {
    let (mut world, entities) = populated_world(count, moving);
    despawn_all(&mut world, &entities);
    world
}

fn spawn_despawn(criterion: &mut Criterion) {
    let mut group = criterion.benchmark_group("spawn_despawn");
    bench_per_count(
        &mut group,
        "spawn (fresh world)",
        |_| World::new(),
        spawn_moving,
    );
    bench_per_count(
        &mut group,
        "spawn (reused slots)",
        emptied_world,
        spawn_moving,
    );
    bench_per_count(
        &mut group,
        "despawn (spawn order)",
        |count| populated_world(count, moving),
        |(world, entities), _| despawn_all(world, entities),
    );
    group.finish();
}

criterion_group!(benches, spawn_despawn);
criterion_main!(benches);
