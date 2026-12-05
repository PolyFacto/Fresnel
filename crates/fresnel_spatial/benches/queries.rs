//! Measures the rebuild and the queries of the spatial index, against a scan of every entity of
//! the world, for worlds of growing size.
//!
//! Run with `cargo bench -p fresnel_spatial`.

use std::hint::black_box;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use fresnel_ecs::{Entity, World};
use fresnel_math::{Vec2, WorldPos};
use fresnel_spatial::{GroundRect, Position, SpatialConfig, SpatialIndex};

/// The numbers of entities of the worlds measured.
const ENTITY_COUNTS: [usize; 3] = [1_000, 10_000, 100_000];

/// The ground each entity has on average, in square tiles.
const TILES_PER_ENTITY: f32 = 4.0;

/// The distance of the `near` queries, in tiles: about the reach of a melee attack.
const NEAR_DISTANCE: f32 = 3.0;

/// The size of the area of the `within` queries, in tiles: about what a screen shows.
const AREA_SIZE: Vec2 = Vec2::new(24.0, 24.0);

/// The number of queries each measure makes, at different points of the world.
const QUERY_COUNT: usize = 64;

/// A small generator of pseudo-random numbers, so that each run measures the same world.
struct Lcg(u64);

impl Lcg {
    /// A number between `low` and `high`.
    fn between(&mut self, low: f32, high: f32) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        #[expect(clippy::cast_precision_loss, reason = "24 bits fit in an f32")]
        let unit = (self.0 >> 40) as f32 / (1u64 << 24) as f32;
        low + unit * (high - low)
    }
}

/// A world of `count` entities spread evenly over a square, and the half side of the square.
fn scattered_world(count: usize) -> (World, f32) {
    #[expect(
        clippy::cast_precision_loss,
        reason = "the counts measured fit in an f32"
    )]
    let half = (count as f32 * TILES_PER_ENTITY).sqrt() / 2.0;
    let mut world = World::new();
    let mut random = Lcg(7);
    for _ in 0..count {
        let x = random.between(-half, half);
        let y = random.between(-half, half);
        world.spawn(Position::new(WorldPos::new(x, y, 0.0)));
    }
    (world, half)
}

/// The points of the world the queries are made at.
fn query_points(half: f32) -> Vec<Vec2> {
    let mut random = Lcg(11);
    (0..QUERY_COUNT)
        .map(|_| Vec2::new(random.between(-half, half), random.between(-half, half)))
        .collect()
}

/// The position of every entity of `world`.
fn positions(world: &mut World) -> Vec<(Entity, WorldPos)> {
    world
        .query::<(Entity, &Position)>()
        .map(|(entity, position)| (entity, position.current))
        .collect()
}

/// Measures the rebuild of the index from the positions of the world.
fn rebuild(criterion: &mut Criterion) {
    let mut group = criterion.benchmark_group("rebuild");
    for count in ENTITY_COUNTS {
        let (mut world, _) = scattered_world(count);
        let positions = positions(&mut world);
        let mut index = SpatialIndex::new(SpatialConfig::default());
        group.bench_with_input(
            BenchmarkId::from_parameter(count),
            &positions,
            |bench, positions| {
                bench.iter(|| index.rebuild(positions.iter().copied()));
            },
        );
    }
    group.finish();
}

/// Measures the queries for the entities near points, against a scan of every entity.
fn near(criterion: &mut Criterion) {
    let mut group = criterion.benchmark_group("near");
    for count in ENTITY_COUNTS {
        let (mut world, half) = scattered_world(count);
        let points = query_points(half);
        let mut index = SpatialIndex::new(SpatialConfig::default());
        index.rebuild(positions(&mut world));
        let distance_squared = NEAR_DISTANCE * NEAR_DISTANCE;

        group.bench_function(BenchmarkId::new("index", count), |bench| {
            bench.iter(|| {
                points
                    .iter()
                    .map(|&point| index.near(point, NEAR_DISTANCE).count())
                    .sum::<usize>()
            });
        });
        group.bench_function(BenchmarkId::new("scan", count), |bench| {
            bench.iter(|| {
                let mut found = 0;
                for &point in &points {
                    found += world
                        .query::<(Entity, &Position)>()
                        .filter(|(_, position)| {
                            position.current.0.truncate().distance_squared(point)
                                <= distance_squared
                        })
                        .count();
                }
                black_box(found)
            });
        });
    }
    group.finish();
}

/// Measures the queries for the entities inside areas, against a scan of every entity.
fn within(criterion: &mut Criterion) {
    let mut group = criterion.benchmark_group("within");
    for count in ENTITY_COUNTS {
        let (mut world, half) = scattered_world(count);
        let areas: Vec<_> = query_points(half)
            .into_iter()
            .map(|centre| GroundRect::new(centre - AREA_SIZE / 2.0, centre + AREA_SIZE / 2.0))
            .collect();
        let mut index = SpatialIndex::new(SpatialConfig::default());
        index.rebuild(positions(&mut world));

        group.bench_function(BenchmarkId::new("index", count), |bench| {
            bench.iter(|| {
                areas
                    .iter()
                    .map(|&area| index.within(area).count())
                    .sum::<usize>()
            });
        });
        group.bench_function(BenchmarkId::new("scan", count), |bench| {
            bench.iter(|| {
                let mut found = 0;
                for area in &areas {
                    found += world
                        .query::<(Entity, &Position)>()
                        .filter(|(_, position)| area.contains(position.current.0.truncate()))
                        .count();
                }
                black_box(found)
            });
        });
    }
    group.finish();
}

criterion_group!(benches, rebuild, near, within);
criterion_main!(benches);
