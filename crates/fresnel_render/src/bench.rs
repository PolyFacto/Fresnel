//! Measures the preparation of the sprites of a large level, through the spatial index and by a
//! scan of every sprite, on the software adapter of the system.
//!
//! The sprite pass and the device of the tests are internal to the crate, which the benchmarks
//! of `cargo bench` cannot reach: the measure is a test, ignored unless asked for. Run it with:
//!
//! ```text
//! cargo test -p fresnel_render --release -- --ignored --nocapture prepare_sprites_of_a_large_level
//! ```

use std::hint::black_box;
use std::time::{Duration, Instant};

use criterion::{BenchmarkId, Criterion};
use fresnel_ecs::World;
use fresnel_math::{IsoProjection, Vec2};
use fresnel_spatial::Position;

use crate::test_support::{Gpu, TestAssets, index_positions};
use crate::{Camera, Orientation, Placement, RenderConfig, Sprite};

/// The sides of the square levels measured, in tiles: 10,000, 100,000 and 1,000,000 tiles.
const LEVEL_SIDES: [i32; 3] = [100, 317, 1000];

/// The size of a tile on the screen, in reference pixels, as in most isometric games.
const TILE_SIZE_PX: Vec2 = Vec2::new(128.0, 64.0);

/// The screen, the default reference resolution.
const TARGET_SIZE: (u32, u32) = (1920, 1080);

/// A reach of the sprites shorter than the default one, enough for floors and characters.
const SHORT_REACH: f32 = 256.0;

/// A level of `side` × `side` floor tiles, each with its position, and a camera at its centre.
fn level(side: i32, image: fresnel_assets::Handle<fresnel_assets::Image>) -> World {
    let mut world = World::new();
    let centre = Placement::grid(side / 2, side / 2, 0).position();
    world.spawn(Camera::new(centre));
    for x in 0..side {
        for y in 0..side {
            let placement = Placement::grid(x, y, 0);
            world.spawn((
                Position::new(placement.position()),
                Sprite::new(image, placement).with_orientation(Orientation::Flat),
            ));
        }
    }
    world
}

#[test]
#[ignore = "a benchmark: run it in release, as the documentation of the module says"]
fn prepare_sprites_of_a_large_level() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("floor.png", 128, 64, [128, 128, 128, 255]);
    let floor = assets.load("floor.png");
    let config = RenderConfig::new(IsoProjection::new(TILE_SIZE_PX, 64.0));
    let mut pass = gpu.sprite_pass(config);
    let mut short_pass = gpu.sprite_pass(RenderConfig {
        sprite_reach: SHORT_REACH,
        ..config
    });

    let mut criterion = Criterion::default();
    let mut group = criterion.benchmark_group("prepare");
    for side in LEVEL_SIDES {
        let tiles = side * side;
        let mut world = level(side, floor);
        let mut measure = |name: &str, pass: &mut crate::pass::SpritePass, world: &mut World| {
            group.bench_function(BenchmarkId::new(name, tiles), |bencher| {
                // The writes of each preparation are sent to the device out of the time measured:
                // left to pile up, they would slow the next ones down.
                bencher.iter_custom(|iterations| {
                    let mut measured = Duration::ZERO;
                    for _ in 0..iterations {
                        let start = Instant::now();
                        gpu.prepare(pass, black_box(world), &assets.assets, TARGET_SIZE);
                        measured += start.elapsed();
                        gpu.flush();
                    }
                    measured
                });
            });
        };
        measure("scan", &mut pass, &mut world);
        index_positions(&mut world);
        measure("index", &mut pass, &mut world);
        measure("index, short reach", &mut short_pass, &mut world);
        println!("{tiles} tiles: {} sprites drawn", pass.instances().len());
    }
    group.finish();
}
