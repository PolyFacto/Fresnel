//! Measures a step of the physics, the moving bodies then the sensors, in worlds of growing size.
//!
//! Run with `cargo bench -p fresnel_physics`.

use std::hint::black_box;
use std::time::{Duration, Instant};

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use fresnel_ecs::{Schedule, World};
use fresnel_jobs::{JobConfig, JobSystem};
use fresnel_math::{Vec2, WorldPos};
use fresnel_physics::{Collider, Physics, Sensor, Shape, Velocity, move_bodies, update_sensors};
use fresnel_spatial::{Position, SpatialConfig};

/// The numbers of bodies of the worlds measured.
const BODY_COUNTS: [usize; 3] = [1_000, 10_000, 100_000];

/// The side of the square of ground each body has, in tiles: each body stays inside its own
/// square at the start, so that none overlaps another.
const SQUARE_SIDE: f32 = 2.0;

/// One body in this many is static, the others move.
const STATIC_EVERY: usize = 5;

/// One body in this many is also a sensor.
const SENSOR_EVERY: usize = 100;

/// The thickness of the walls around the world, in tiles.
const WALL_THICKNESS: f32 = 1.0;

/// The fastest a body moves, in tiles per second: about a running character.
const TOP_SPEED: f32 = 6.0;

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

/// A world of `count` bodies on a square grid, one per square of ground: rectangles for the
/// static ones, circles moving in random directions for the others, some of them sensors. Four
/// long walls close the grid, larger than a cell of the index.
fn crowded_world(count: usize) -> World {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "the counts measured fit in an f32, and their square root in a usize"
    )]
    let columns = (count as f32).sqrt().ceil() as usize;
    let mut world = World::new();
    world.insert_resource(Physics::new(SpatialConfig::default()));
    let mut random = Lcg(7);
    for body in 0..count {
        #[expect(
            clippy::cast_precision_loss,
            reason = "the counts measured fit in an f32"
        )]
        let square = Vec2::new((body % columns) as f32, (body / columns) as f32) * SQUARE_SIDE;
        let quarter = SQUARE_SIDE / 4.0;
        let point = square + Vec2::splat(SQUARE_SIDE / 2.0);
        let point = point
            + Vec2::new(
                random.between(-quarter, quarter),
                random.between(-quarter, quarter),
            );
        let position = Position::new(WorldPos(point.extend(0.0)));
        if body % STATIC_EVERY == 0 {
            let size = Vec2::new(random.between(0.2, 1.0), random.between(0.2, 1.0));
            world.spawn((position, Collider::new(Shape::rect(size))));
            continue;
        }
        let shape = Shape::circle(random.between(0.1, quarter));
        let velocity = Velocity(Vec2::new(
            random.between(-TOP_SPEED, TOP_SPEED),
            random.between(-TOP_SPEED, TOP_SPEED),
        ));
        let entity = world.spawn((position, Collider::new(shape), velocity));
        if body % SENSOR_EVERY == 1 {
            world.insert(entity, Sensor::new(Shape::circle(SQUARE_SIDE * 2.0)));
        }
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "the counts measured fit in an f32"
    )]
    let length = columns as f32 * SQUARE_SIDE;
    let middle = length / 2.0;
    for (point, size) in [
        (
            Vec2::new(middle, -WALL_THICKNESS),
            Vec2::new(length, WALL_THICKNESS),
        ),
        (
            Vec2::new(middle, length + WALL_THICKNESS),
            Vec2::new(length, WALL_THICKNESS),
        ),
        (
            Vec2::new(-WALL_THICKNESS, middle),
            Vec2::new(WALL_THICKNESS, length),
        ),
        (
            Vec2::new(length + WALL_THICKNESS, middle),
            Vec2::new(WALL_THICKNESS, length),
        ),
    ] {
        world.spawn((
            Position::new(WorldPos(point.extend(0.0))),
            Collider::new(Shape::rect(size)),
        ));
    }
    world
}

/// Measures one step of the physics, each from the same world.
fn step(criterion: &mut Criterion) {
    let jobs = JobSystem::new(JobConfig::default()).unwrap();
    let mut schedule = Schedule::new();
    schedule.add_system(move_bodies).add_system(update_sensors);
    let mut group = criterion.benchmark_group("step");
    for count in BODY_COUNTS {
        let mut world = crowded_world(count);
        // A first step, so that the buffers of the physics are allocated as in a running game.
        schedule.run(&mut world, &jobs);
        let start = world.snapshot();
        group.bench_with_input(BenchmarkId::from_parameter(count), &count, |bench, _| {
            bench.iter_custom(|iterations| {
                let mut total = Duration::ZERO;
                for _ in 0..iterations {
                    world.restore(&start);
                    let begin = Instant::now();
                    schedule.run(black_box(&mut world), &jobs);
                    total += begin.elapsed();
                }
                total
            });
        });
    }
    group.finish();
}

criterion_group!(benches, step);
criterion_main!(benches);
