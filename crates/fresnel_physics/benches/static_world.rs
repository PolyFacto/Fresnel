//! Time of the static world's bake, and of its queries on a full course.
//!
//! ```text
//! cargo bench -p fresnel_physics --bench static_world
//! ```
//!
//! The pieces are the test kit's (`tests/kit`), as Blender exported them.
//!
//! - `bake/hole`: the test hole, 10 pieces.
//! - `bake/course`: a field of 16 × 16 pieces, every piece of the kit in turn, turned every way: a full course
//!   and more (an 18-hole course is about 200 pieces).
//! - `queries/sweep_sphere`, `queries/sphere_contacts`, `queries/cast_ray`, on that course, for 1,000 places
//!   picked at random over it: a ball a little above the felt, moving 2 cm (a substep of a fast ball, 10 m/s
//!   at 60 ticks per second and 8 substeps) in a random direction, slightly downwards; the ray of a camera
//!   looking down at 40° onto the place. Criterion reports the throughput, in queries per second.

#[path = "../tests/static_world/kit.rs"]
mod kit;

use std::hint::black_box;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use fresnel_app::Turn;
use fresnel_core::Rng;
use fresnel_core::math::{Ray, Vec3};
use kit::{BALL_RADIUS_M, FELT_M, Kit, Piece};

/// Tiles along each side of the course.
const COURSE_SIDE: i32 = 16;
/// Queries per measured iteration.
const QUERY_COUNT: usize = 1_000;
/// How far the ball moves in a query, in meters.
const SUBSTEP_MOTION_M: f32 = 0.02;
/// How far it moves down in that time, in meters: gravity over a substep.
const SUBSTEP_FALL_M: f32 = 0.000_1;
/// Height of the ball's center above the felt of a flat piece, in meters, beyond its radius.
const CLEARANCE_M: f32 = 0.001;
/// Seed of the places: the same in every run, so that runs compare.
const SEED: u64 = 0xC0_115E;
/// The camera's ray: down at about 40° (a rise of 1.2 over a run of √2), from 10 m away.
const VIEW_DIRECTION: Vec3 = Vec3::new(-1.0, 1.0, -1.2);
const VIEW_DISTANCE_M: f32 = 10.0;

/// A field of `side` × `side` tiles, every piece of the kit in turn, each turned a quarter more than the one
/// before it in its row's start: its pieces meet at every seam.
fn course(side: i32) -> Vec<(Piece, Vec3, Turn)> {
    (0..side)
        .flat_map(|row| (0..side).map(move |column| (column, row)))
        .zip((0..Piece::ALL.len()).cycle())
        .map(|((column, row), index)| {
            let turns = (index + row.unsigned_abs() as usize) % 4;
            (
                Piece::ALL[index],
                kit::tile_center((column, row)),
                Turn::new(turns as u8),
            )
        })
        .collect()
}

/// The ball's places and motions for the queries: over the course, above its flat pieces' felt.
fn moves(side: i32) -> Vec<(Vec3, Vec3)> {
    let mut rng = Rng::new(SEED, 0);
    let extent_m = side as f32 - 1.0;
    (0..QUERY_COUNT)
        .map(|_| {
            let center = Vec3::new(
                rng.range_f32(0.0..extent_m),
                rng.range_f32(0.0..extent_m),
                FELT_M + BALL_RADIUS_M + CLEARANCE_M,
            );
            // A random direction, without trigonometry: a point of the square, scaled to the motion's length.
            let heading = Vec3::new(rng.range_f32(-1.0..1.0), rng.range_f32(-1.0..1.0), 0.0)
                .normalize_or(Vec3::X);
            let motion = heading * SUBSTEP_MOTION_M - Vec3::Z * SUBSTEP_FALL_M;
            (center, motion)
        })
        .collect()
}

fn bake(c: &mut Criterion) {
    let kit = Kit::load();
    let mut group = c.benchmark_group("bake");
    for (name, layout) in [("hole", kit::hole()), ("course", course(COURSE_SIDE))] {
        group.bench_function(name, |b| {
            b.iter(|| black_box(kit.world(black_box(&layout))))
        });
    }
    group.finish();
}

fn queries(c: &mut Criterion) {
    let kit = Kit::load();
    let world = kit.world(&course(COURSE_SIDE));
    let moves = moves(COURSE_SIDE);
    let mut group = c.benchmark_group("queries");
    group.throughput(Throughput::Elements(QUERY_COUNT as u64));
    group.bench_function("sweep_sphere", |b| {
        b.iter(|| {
            for &(center, motion) in &moves {
                black_box(world.sweep_sphere(black_box(center), BALL_RADIUS_M, black_box(motion)));
            }
        });
    });
    let mut contacts = Vec::new();
    group.bench_function("sphere_contacts", |b| {
        b.iter(|| {
            for &(center, _) in &moves {
                world.sphere_contacts(black_box(center), BALL_RADIUS_M, &mut contacts);
                black_box(&contacts);
            }
        });
    });
    let direction = VIEW_DIRECTION.normalize();
    group.bench_function("cast_ray", |b| {
        b.iter(|| {
            for &(center, _) in &moves {
                let ray = Ray::new(center - direction * VIEW_DISTANCE_M, direction);
                black_box(world.cast_ray(black_box(ray)));
            }
        });
    });
    group.finish();
}

criterion_group!(benches, bake, queries);
criterion_main!(benches);
