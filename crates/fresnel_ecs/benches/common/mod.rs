//! Components, worlds and the measurement loop shared by the ECS benchmarks.

use criterion::measurement::WallTime;
use criterion::{BenchmarkGroup, BenchmarkId, Throughput};
use fresnel_ecs::{Bundle, Component, Entity, World};

/// Entities each benchmark operates on: a busy scene, then ten times more.
const ENTITY_COUNTS: [usize; 2] = [10_000, 100_000];

/// Where a moving entity is, in meters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    pub x_m: f32,
    pub y_m: f32,
    pub z_m: f32,
}

impl Component for Position {}

/// How fast a moving entity goes, in meters per second.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Velocity {
    pub x_m_per_s: f32,
    pub y_m_per_s: f32,
    pub z_m_per_s: f32,
}

impl Component for Velocity {}

/// The components of the `index`-th moving entity: distinct values, so that no column holds a single repeated
/// constant.
pub fn moving(index: usize) -> (Position, Velocity) {
    let value = index as f32;
    (
        Position {
            x_m: value,
            y_m: -value,
            z_m: 0.0,
        },
        Velocity {
            x_m_per_s: 1.0,
            y_m_per_s: value,
            z_m_per_s: -1.0,
        },
    )
}

/// A world with `count` entities spawned from `bundle(index)`, and their handles in spawn order.
pub fn populated_world<B: Bundle>(
    count: usize,
    bundle: impl Fn(usize) -> B,
) -> (World, Vec<Entity>) {
    let mut world = World::new();
    let entities = (0..count).map(|index| world.spawn(bundle(index))).collect();
    (world, entities)
}

/// Calls `bench(group, id, count)` for each entry of [`ENTITY_COUNTS`], where `id` names the benchmark
/// `name/<count>`, with `group` reporting throughput per entity.
pub fn for_each_count(
    group: &mut BenchmarkGroup<'_, WallTime>,
    name: &str,
    mut bench: impl FnMut(&mut BenchmarkGroup<'_, WallTime>, BenchmarkId, usize),
) {
    for count in ENTITY_COUNTS {
        let elements = u64::try_from(count).expect("an entity count fits in 64 bits");
        group.throughput(Throughput::Elements(elements));
        bench(group, BenchmarkId::new(name, count), count);
    }
}
