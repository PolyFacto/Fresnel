//! Measures the preparation of the sprites of a large level, through the spatial index and by a
//! scan of every sprite, on the software adapter of the system, and the time the GPU spends on
//! each pass of a frame.
//!
//! The passes and the device of the tests are internal to the crate, which the benchmarks of
//! `cargo bench` cannot reach: the measures are tests, ignored unless asked for. Run each one on
//! its own, with:
//!
//! ```text
//! cargo test -p fresnel_render --release -- --ignored --nocapture prepare_sprites_of_a_large_level
//! cargo test -p fresnel_render --release -- --ignored --nocapture draw_a_frame_on_the_gpu
//! ```

use std::hint::black_box;
use std::time::{Duration, Instant};

use criterion::{BenchmarkId, Criterion};
use fresnel_ecs::World;
use fresnel_math::{IsoProjection, Vec2};
use fresnel_spatial::Position;

use crate::hdr::TonemapPass;
use crate::test_support::{Gpu, TestAssets, index_positions};
use crate::{Camera, Orientation, Placement, RenderConfig, Sprite};

/// The sides of the square levels measured, in tiles: 10,000, 100,000 and 1,000,000 tiles.
const LEVEL_SIDES: [i32; 3] = [100, 317, 1000];

/// The size of a tile on the screen, in reference pixels, as in most isometric games.
const TILE_SIZE_PX: Vec2 = Vec2::new(128.0, 64.0);

/// The screen, the default reference resolution.
const TARGET_SIZE: (u32, u32) = (1920, 1080);

/// The format of the output of the frames measured, as the surface of a window.
const OUTPUT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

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

/// The screens the frames are measured on: the default reference resolution, the Steam Deck, and
/// 4K.
const SCREENS: [(u32, u32); 3] = [(1920, 1080), (1280, 800), (3840, 2160)];

/// The side of the level of the frames measured, in tiles: about 1,100 of them are in view.
const FRAME_LEVEL_SIDE: i32 = 100;

/// How many frames are measured on each screen.
const FRAMES_MEASURED: usize = 300;

/// The timestamps of one frame: before the sprites, between the sprites and the tonemapping, and
/// after the tonemapping.
const TIMESTAMPS: u32 = 3;

/// Bytes of one timestamp.
const TIMESTAMP_BYTES: u64 = size_of::<u64>() as u64;

/// The GPU time of each pass of the frame, from its timestamps, in microseconds.
fn pass_times(timestamps: &[u64], period_ns: f64) -> [f64; 2] {
    const NS_PER_US: f64 = 1000.0;
    #[expect(
        clippy::cast_precision_loss,
        reason = "a pass lasts far fewer ticks than 2^52, which `f64` holds exactly"
    )]
    let time = |start: u64, end: u64| (end - start) as f64 * period_ns / NS_PER_US;
    [
        time(timestamps[0], timestamps[1]),
        time(timestamps[1], timestamps[2]),
    ]
}

/// The median of `times`, which it sorts.
fn median(times: &mut [f64]) -> f64 {
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

#[test]
#[ignore = "a measure on the GPU: run it in release, as the documentation of the module says"]
fn draw_a_frame_on_the_gpu() {
    let gpu = Gpu::timed();
    let (device, queue) = (gpu.device(), gpu.queue());
    let mut assets = TestAssets::new();
    assets.write("floor.png", 128, 64, [128, 128, 128, 255]);
    let floor = assets.load("floor.png");
    let mut sprites = gpu.sprite_pass(RenderConfig::new(IsoProjection::new(TILE_SIZE_PX, 64.0)));
    let mut tonemap = TonemapPass::new(device, OUTPUT_FORMAT);
    let mut world = level(FRAME_LEVEL_SIDE, floor);
    index_positions(&mut world);

    let period_ns = f64::from(queue.get_timestamp_period());
    let queries = device.create_query_set(&wgpu::QuerySetDescriptor {
        label: Some("frame timestamps"),
        ty: wgpu::QueryType::Timestamp,
        count: TIMESTAMPS,
    });
    let resolved = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("frame timestamps"),
        size: u64::from(TIMESTAMPS) * TIMESTAMP_BYTES,
        usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("frame timestamps readback"),
        size: resolved.size(),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    for (width, height) in SCREENS {
        gpu.prepare(&mut sprites, &mut world, &assets.assets, (width, height));
        tonemap.fit(device, (width, height));
        let output = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("measured output"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: OUTPUT_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let output = output.create_view(&wgpu::TextureViewDescriptor::default());

        let mut times = [Vec::new(), Vec::new()];
        for _ in 0..FRAMES_MEASURED {
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            encoder.write_timestamp(&queries, 0);
            sprites.encode(&mut encoder, tonemap.source());
            encoder.write_timestamp(&queries, 1);
            tonemap.encode(&mut encoder, &output);
            encoder.write_timestamp(&queries, 2);
            encoder.resolve_query_set(&queries, 0..TIMESTAMPS, &resolved, 0);
            encoder.copy_buffer_to_buffer(&resolved, 0, &readback, 0, resolved.size());
            queue.submit([encoder.finish()]);
            readback
                .slice(..)
                .map_async(wgpu::MapMode::Read, |result| result.unwrap());
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            let pass_time = {
                let mapped = readback.slice(..).get_mapped_range().unwrap();
                pass_times(bytemuck::cast_slice(&mapped), period_ns)
            };
            readback.unmap();
            for (pass, time) in times.iter_mut().zip(pass_time) {
                pass.push(time);
            }
        }
        let [sprite_times, tonemap_times] = &mut times;
        println!(
            "{width}×{height}, {} sprites: sprites {:.1} µs, tonemapping {:.1} µs",
            sprites.instances().len(),
            median(sprite_times),
            median(tonemap_times),
        );
    }
}
