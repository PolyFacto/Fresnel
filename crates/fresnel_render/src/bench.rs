//! Measures the preparation of the sprites of a large level, through the spatial index and by a
//! scan of every sprite, and the preparation of many particles, on the software adapter of the
//! system, the time the GPU spends on each pass of a frame, with each post-processing effect,
//! the cost of many dynamic lights, on the CPU and on the GPU, and the cost of the screen-space
//! reflections and of the shadows, on the GPU.
//!
//! The passes and the device of the tests are internal to the crate, which the benchmarks of
//! `cargo bench` cannot reach: the measures are tests, ignored unless asked for. Run each one on
//! its own, with:
//!
//! ```text
//! cargo test -p fresnel_render --release -- --ignored --nocapture prepare_sprites_of_a_large_level
//! cargo test -p fresnel_render --release -- --ignored --nocapture prepare_many_particles
//! cargo test -p fresnel_render --release -- --ignored --nocapture draw_a_frame_on_the_gpu
//! cargo test -p fresnel_render --release -- --ignored --nocapture draw_many_lights
//! cargo test -p fresnel_render --release -- --ignored --nocapture draw_reflections
//! cargo test -p fresnel_render --release -- --ignored --nocapture draw_shadows
//! ```

use std::hint::black_box;
use std::time::{Duration, Instant};

use criterion::measurement::WallTime;
use criterion::{BenchmarkGroup, BenchmarkId, Criterion};
use fresnel_assets::{Assets, Handle, Image};
use fresnel_ecs::World;
use fresnel_math::{IsoProjection, ScreenPos, Vec2, Vec3, WorldPos};
use fresnel_spatial::Position;

use crate::hdr::TonemapPass;
use crate::pass::SpritePass;
use crate::test_support::{Gpu, TestAssets, index_positions};
use crate::view::size_to_vec2;
use crate::{
    Blend, Bloom, Camera, ColorGrading, Exposure, Light, Orientation, Particle, ParticleGroup,
    Particles, Placement, PostProcess, RenderConfig, Sprite, Vignette,
};

/// The sides of the square levels measured, in tiles: 10,000, 100,000 and 1,000,000 tiles.
const LEVEL_SIDES: [i32; 3] = [100, 317, 1000];

/// The size of a tile on the screen, in reference pixels, as in most isometric games.
const TILE_SIZE_PX: Vec2 = Vec2::new(128.0, 64.0);

/// The pixels by which one unit of height raises a point, as in most isometric games.
const HEIGHT_PX_PER_UNIT: f32 = 64.0;

/// The screen, the default reference resolution.
const TARGET_SIZE: (u32, u32) = (1920, 1080);

/// The format of the output of the frames measured, as the surface of a window.
const OUTPUT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// A reach of the sprites shorter than the default one, enough for floors and characters.
const SHORT_REACH: f32 = 256.0;

/// The projection of the levels measured.
fn projection() -> IsoProjection {
    IsoProjection::new(TILE_SIZE_PX, HEIGHT_PX_PER_UNIT)
}

/// A level of `side` × `side` floor tiles, each with its position, and a camera at its centre.
fn level(side: i32, image: Handle<Image>) -> World {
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

/// Measures the preparation of `world` with `pass`, for a target of `TARGET_SIZE`, as `id` in
/// `group`.
fn bench_prepare(
    group: &mut BenchmarkGroup<'_, WallTime>,
    id: BenchmarkId,
    gpu: &Gpu,
    pass: &mut SpritePass,
    world: &mut World,
    assets: &Assets,
) {
    group.bench_function(id, |bencher| {
        // The writes of each preparation are sent to the device out of the time measured: left
        // to pile up, they would slow the next ones down.
        bencher.iter_custom(|iterations| {
            let mut measured = Duration::ZERO;
            for _ in 0..iterations {
                let start = Instant::now();
                gpu.prepare(pass, black_box(world), assets, TARGET_SIZE);
                measured += start.elapsed();
                gpu.flush();
            }
            measured
        });
    });
}

#[test]
#[ignore = "a benchmark: run it in release, as the documentation of the module says"]
fn prepare_sprites_of_a_large_level() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("floor.png", 128, 64, [128, 128, 128, 255]);
    let floor = assets.load("floor.png");
    let config = RenderConfig::new(projection());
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
        let mut measure = |name: &str, pass: &mut SpritePass, world: &mut World| {
            let id = BenchmarkId::new(name, tiles);
            bench_prepare(&mut group, id, gpu, pass, world, &assets.assets);
        };
        measure("scan", &mut pass, &mut world);
        index_positions(&mut world);
        measure("index", &mut pass, &mut world);
        measure("index, short reach", &mut short_pass, &mut world);
        println!("{tiles} tiles: {} sprites drawn", pass.instances().len());
    }
    group.finish();
}

/// The numbers of particles measured.
const PARTICLE_COUNTS: [u32; 3] = [10_000, 100_000, 1_000_000];

/// How many groups the particles measured are split into, blended by their opacity and added in
/// turn.
const PARTICLE_GROUPS: u32 = 8;

/// The size of the particles measured, in reference pixels.
const PARTICLE_SIZE_PX: f32 = 16.0;

/// The `i`-th point of the R2 sequence, from `0.0` to `1.0` along each axis: points spread
/// evenly without a generator of random numbers.
fn r2(i: u32) -> Vec2 {
    const R2: [f64; 2] = [0.754_877_666_246_692_7, 0.569_840_290_998_053_3];
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a fraction from 0 to 1 is precise enough in `f32` to place a particle"
    )]
    let [x, y] = R2.map(|step| (step * f64::from(i)).fract() as f32);
    Vec2::new(x, y)
}

/// Inserts into `world` `count` particles of `image`, in `PARTICLE_GROUPS` groups, spread evenly
/// on the ground over a screen of `TARGET_SIZE` centred on `camera`, moved by `offset` reference
/// pixels on the screen.
fn insert_particles(
    world: &mut World,
    count: u32,
    image: Handle<Image>,
    camera: WorldPos,
    offset: Vec2,
) {
    let projection = projection();
    let centre = projection.to_screen(camera).0 + offset;
    let screen = size_to_vec2(TARGET_SIZE);
    let mut particles = Particles::new();
    let mut index = 0;
    for group in 0..PARTICLE_GROUPS {
        let blend = if group.is_multiple_of(2) {
            Blend::Alpha
        } else {
            Blend::Additive
        };
        let group = ParticleGroup {
            image,
            region: None,
            blend,
            position: camera,
        };
        for particle in particles.push_group(group, (count / PARTICLE_GROUPS) as usize) {
            let on_screen = centre + (r2(index) - Vec2::splat(0.5)) * screen;
            *particle = Particle {
                position: projection.to_world(ScreenPos(on_screen), 0.0),
                size: PARTICLE_SIZE_PX,
                rotation: 0.0,
                color: [1.0; 4],
            };
            index += 1;
        }
    }
    world.insert_resource(particles);
}

#[test]
#[ignore = "a benchmark: run it in release, as the documentation of the module says"]
fn prepare_many_particles() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("particle.png", 32, 32, [255, 255, 255, 128]);
    let image = assets.load("particle.png");
    let mut pass = gpu.sprite_pass(RenderConfig::new(projection()));

    let mut criterion = Criterion::default();
    let mut group = criterion.benchmark_group("prepare particles");
    // Two screens below: none of the particles is drawn.
    let out_of_view = Vec2::new(0.0, 2.0 * size_to_vec2(TARGET_SIZE).y);
    for count in PARTICLE_COUNTS {
        for (name, offset) in [("in view", Vec2::ZERO), ("out of view", out_of_view)] {
            let mut world = World::new();
            world.spawn(Camera::new(WorldPos::ZERO));
            insert_particles(&mut world, count, image, WorldPos::ZERO, offset);
            let id = BenchmarkId::new(name, count);
            bench_prepare(&mut group, id, gpu, &mut pass, &mut world, &assets.assets);
            println!(
                "{count} particles {name}: {} drawn",
                pass.particle_instances().len()
            );
        }
    }
    group.finish();
}

/// The screens the frames are measured on: the default reference resolution, the Steam Deck, and
/// 4K.
const SCREENS: [(u32, u32); 3] = [(1920, 1080), (1280, 800), (3840, 2160)];

/// The side of the level of the frames measured, in tiles: about 1,100 of them are in view.
const FRAME_LEVEL_SIDE: i32 = 100;

/// The numbers of particles drawn over the level of the frames measured.
const FRAME_PARTICLE_COUNTS: [u32; 2] = [10_000, 100_000];

/// How many frames are measured on each screen.
const FRAMES_MEASURED: usize = 300;

/// The timestamps of one frame: before the opaque pass, then after it, after the lighting, after
/// the reflections, after the transparency pass, after the bloom and after the tonemapping.
const TIMESTAMPS: u32 = 7;

/// The passes of a frame measured, between its timestamps: the opaque pass, the lighting, the
/// reflections, the transparency pass, the bloom and the tonemapping, with the other effects.
const PASSES: usize = TIMESTAMPS as usize - 1;

/// Bytes of one timestamp.
const TIMESTAMP_BYTES: u64 = size_of::<u64>() as u64;

/// The GPU time of each pass of the frame, from its timestamps, in microseconds.
fn pass_times(timestamps: &[u64], period_ns: f64) -> [f64; PASSES] {
    const NS_PER_US: f64 = 1000.0;
    #[expect(
        clippy::cast_precision_loss,
        reason = "a pass lasts far fewer ticks than 2^52, which `f64` holds exactly"
    )]
    let time = |start: u64, end: u64| (end - start) as f64 * period_ns / NS_PER_US;
    std::array::from_fn(|pass| time(timestamps[pass], timestamps[pass + 1]))
}

/// The median of `times`, which it sorts.
fn median(times: &mut [f64]) -> f64 {
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

/// The query set of the timestamps of a frame, and the buffers they are read back through.
struct Timestamps {
    queries: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    readback: wgpu::Buffer,
    /// Nanoseconds per tick of the timestamps.
    period_ns: f64,
}

impl Timestamps {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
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
        Self {
            queries,
            resolved,
            readback,
            period_ns: f64::from(queue.get_timestamp_period()),
        }
    }

    /// The median GPU time of each pass of `world`, drawn by `sprites` and `tonemap` into an
    /// output of `width` by `height` pixels, with the effects of `post`, in microseconds: the
    /// opaque pass, the lighting, the reflections, the transparency pass, the bloom and the
    /// tonemapping.
    fn frame_times(
        &self,
        gpu: &Gpu,
        assets: &Assets,
        (sprites, tonemap): (&mut SpritePass, &mut TonemapPass),
        world: &mut World,
        post: &PostProcess,
        (width, height): (u32, u32),
    ) -> [f64; PASSES] {
        let (device, queue) = (gpu.device(), gpu.queue());
        gpu.prepare(sprites, world, assets, (width, height));
        tonemap.fit(device, (width, height));
        tonemap.prepare(device, queue, post);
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

        let mut times: [Vec<f64>; PASSES] = std::array::from_fn(|_| Vec::new());
        for _ in 0..FRAMES_MEASURED {
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            encoder.write_timestamp(&self.queries, 0);
            sprites.encode_opaque(&mut encoder);
            encoder.write_timestamp(&self.queries, 1);
            sprites.encode_lighting(&mut encoder, tonemap.source());
            encoder.write_timestamp(&self.queries, 2);
            sprites.encode_reflections(&mut encoder, tonemap.source());
            encoder.write_timestamp(&self.queries, 3);
            sprites.encode_transparent(&mut encoder, tonemap.source());
            encoder.write_timestamp(&self.queries, 4);
            tonemap.encode_bloom(&mut encoder);
            encoder.write_timestamp(&self.queries, 5);
            tonemap.encode_tonemap(&mut encoder, &output);
            encoder.write_timestamp(&self.queries, 6);
            encoder.resolve_query_set(&self.queries, 0..TIMESTAMPS, &self.resolved, 0);
            encoder.copy_buffer_to_buffer(
                &self.resolved,
                0,
                &self.readback,
                0,
                self.resolved.size(),
            );
            queue.submit([encoder.finish()]);
            self.readback
                .slice(..)
                .map_async(wgpu::MapMode::Read, |result| result.unwrap());
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            let pass_time = {
                let mapped = self.readback.slice(..).get_mapped_range().unwrap();
                pass_times(bytemuck::cast_slice(&mapped), self.period_ns)
            };
            self.readback.unmap();
            for (pass, time) in times.iter_mut().zip(pass_time) {
                pass.push(time);
            }
        }
        times.map(|mut times| median(&mut times))
    }
}

/// The post-processing of the frames measured: none, each effect alone, then all of them.
fn post_processes() -> [(&'static str, PostProcess); 6] {
    let exposure = Exposure { ev: 0.5 };
    let bloom = Bloom {
        intensity: 0.5,
        ..Bloom::default()
    };
    let color_grading = ColorGrading {
        temperature: 0.2,
        contrast: 0.1,
        saturation: 0.1,
        ..ColorGrading::default()
    };
    let vignette = Vignette {
        intensity: 0.3,
        ..Vignette::default()
    };
    let none = PostProcess::default();
    [
        ("no effect", none),
        ("exposure", PostProcess { exposure, ..none }),
        ("bloom", PostProcess { bloom, ..none }),
        (
            "colour grading",
            PostProcess {
                color_grading,
                ..none
            },
        ),
        ("vignette", PostProcess { vignette, ..none }),
        (
            "every effect",
            PostProcess {
                exposure,
                bloom,
                color_grading,
                vignette,
            },
        ),
    ]
}

#[test]
#[ignore = "a measure on the GPU: run it in release, as the documentation of the module says"]
fn draw_a_frame_on_the_gpu() {
    let gpu = Gpu::timed();
    let mut assets = TestAssets::new();
    assets.write("floor.png", 128, 64, [128, 128, 128, 255]);
    assets.write("particle.png", 32, 32, [255, 255, 255, 128]);
    let floor = assets.load("floor.png");
    let particle = assets.load("particle.png");
    let mut sprites = gpu.sprite_pass(RenderConfig::new(projection()));
    let mut tonemap = TonemapPass::new(gpu.device(), OUTPUT_FORMAT);
    let timestamps = Timestamps::new(gpu.device(), gpu.queue());
    let mut world = level(FRAME_LEVEL_SIDE, floor);
    index_positions(&mut world);

    for size in SCREENS {
        for (name, post) in post_processes() {
            let [opaque, lighting, _, _, bloom, tonemapping] = timestamps.frame_times(
                &gpu,
                &assets.assets,
                (&mut sprites, &mut tonemap),
                &mut world,
                &post,
                size,
            );
            println!(
                "{}×{}, {} sprites, {name}: opaque {opaque:.1} µs, lighting {lighting:.1} µs, \
                 sprites lit {:.1} µs, bloom {bloom:.1} µs, tonemapping {tonemapping:.1} µs",
                size.0,
                size.1,
                sprites.instances().len(),
                opaque + lighting,
            );
        }
    }

    let camera = Placement::grid(FRAME_LEVEL_SIDE / 2, FRAME_LEVEL_SIDE / 2, 0).position();
    for count in FRAME_PARTICLE_COUNTS {
        insert_particles(&mut world, count, particle, camera, Vec2::ZERO);
        let [opaque, lighting, _, transparency, _, _] = timestamps.frame_times(
            &gpu,
            &assets.assets,
            (&mut sprites, &mut tonemap),
            &mut world,
            &PostProcess::default(),
            TARGET_SIZE,
        );
        println!(
            "{}×{}, {} sprites and {} particles of {PARTICLE_SIZE_PX} pixels: sprites and \
             particles {:.1} µs",
            TARGET_SIZE.0,
            TARGET_SIZE.1,
            sprites.instances().len(),
            sprites.particle_instances().len(),
            opaque + lighting + transparency,
        );
    }
}

/// The numbers of lights measured, spread over the screen.
const LIGHT_COUNTS: [u32; 6] = [0, 16, 64, 256, 1024, 4096];

/// The reaches of the lights measured, in tiles: a torch, and a large lamp.
const LIGHT_REACHES: [f32; 2] = [4.0, 12.0];

/// The height of the lights measured above the floor, in world units.
const LIGHT_HEIGHT: f32 = 1.0;

/// How many preparations of the lights are measured on each screen.
const PREPARATIONS_MEASURED: usize = 50;

/// Spawns `count` point lights of `reach`, spread evenly over a screen of `size` pixels centred
/// on `camera`, `LIGHT_HEIGHT` above the floor, each with its position, casting shadows if
/// `shadows`.
fn spawn_lights(
    world: &mut World,
    (count, reach, shadows): (u32, f32, bool),
    camera: WorldPos,
    size: (u32, u32),
) {
    let projection = projection();
    let centre = projection.to_screen(camera).0;
    let screen = size_to_vec2(size);
    for i in 0..count {
        let on_screen = centre + (r2(i) - Vec2::splat(0.5)) * screen;
        let ground = projection.to_world(ScreenPos(on_screen), 0.0);
        let position = WorldPos::new(ground.0.x, ground.0.y, LIGHT_HEIGHT);
        let light = Light::point([255, 200, 150], 1.0, reach)
            .with_position(position)
            .with_shadows(shadows);
        world.spawn((Position::new(position), light));
    }
}

/// The median time `pass` takes to prepare `world` for a target of `size` pixels, on the CPU,
/// in microseconds.
fn prepare_time(
    gpu: &Gpu,
    pass: &mut SpritePass,
    world: &mut World,
    assets: &Assets,
    size: (u32, u32),
) -> f64 {
    const US_PER_S: f64 = 1_000_000.0;
    let mut times: Vec<f64> = (0..PREPARATIONS_MEASURED)
        .map(|_| {
            let start = Instant::now();
            gpu.prepare(pass, world, assets, size);
            let time = start.elapsed().as_secs_f64() * US_PER_S;
            gpu.flush();
            time
        })
        .collect();
    median(&mut times)
}

#[test]
#[ignore = "a measure on the GPU: run it in release, as the documentation of the module says"]
fn draw_many_lights() {
    let gpu = Gpu::timed();
    let mut assets = TestAssets::new();
    assets.write("floor.png", 128, 64, [128, 128, 128, 255]);
    let floor = assets.load("floor.png");
    let mut sprites = gpu.sprite_pass(RenderConfig::new(projection()));
    let mut tonemap = TonemapPass::new(gpu.device(), OUTPUT_FORMAT);
    let timestamps = Timestamps::new(gpu.device(), gpu.queue());
    let camera = Placement::grid(FRAME_LEVEL_SIDE / 2, FRAME_LEVEL_SIDE / 2, 0).position();

    for size in [SCREENS[0], SCREENS[2]] {
        for reach in LIGHT_REACHES {
            for count in LIGHT_COUNTS {
                let mut world = level(FRAME_LEVEL_SIDE, floor);
                spawn_lights(&mut world, (count, reach, false), camera, size);
                index_positions(&mut world);
                let prepare = prepare_time(&gpu, &mut sprites, &mut world, &assets.assets, size);
                let [_, lighting, _, _, _, _] = timestamps.frame_times(
                    &gpu,
                    &assets.assets,
                    (&mut sprites, &mut tonemap),
                    &mut world,
                    &PostProcess::default(),
                    size,
                );
                let (width, height) = size;
                println!(
                    "{width}×{height}, {count} lights of reach {reach}, without shadows: \
                     prepare {prepare:.1} µs, lighting {lighting:.1} µs",
                );
            }
        }
    }
}

/// The ORM maps of the floors whose reflections are measured: none, fully rough, a satin metal,
/// whose reflections are blurred, and a polished metal.
const FLOOR_ORMS: [(&str, Option<[u8; 4]>); 4] = [
    ("no ORM map", None),
    ("rough", Some([255, 255, 0, 255])),
    ("satin metal", Some([255, 90, 255, 255])),
    ("polished metal", Some([255, 0, 255, 255])),
];

/// The tiles between two pillars standing on the floors whose reflections are measured, along
/// each axis.
const PILLAR_SPACING: i32 = 3;

#[test]
#[ignore = "a measure on the GPU: run it in release, as the documentation of the module says"]
fn draw_reflections() {
    let gpu = Gpu::timed();
    let mut assets = TestAssets::new();
    assets.write("floor.png", 128, 64, [128, 128, 128, 255]);
    assets.write("pillar.png", 64, 192, [200, 60, 40, 255]);
    let floor = assets.load("floor.png");
    let pillar = assets.load("pillar.png");
    let mut sprites = gpu.sprite_pass(RenderConfig::new(projection()));
    let mut tonemap = TonemapPass::new(gpu.device(), OUTPUT_FORMAT);
    let timestamps = Timestamps::new(gpu.device(), gpu.queue());

    for (i, (name, orm)) in FLOOR_ORMS.into_iter().enumerate() {
        let orm_map = orm.map(|texel| {
            let file = format!("orm_{i}.png");
            assets.write(&file, 128, 64, texel);
            assets.load(&file)
        });
        for pillars in [false, true] {
            let mut world = level(FRAME_LEVEL_SIDE, floor);
            if let Some(orm_map) = orm_map {
                for sprite in world.query::<&mut Sprite>() {
                    *sprite = sprite.with_orm_map(orm_map);
                }
            }
            if pillars {
                spawn_pillars(&mut world, pillar);
            }
            index_positions(&mut world);
            for size in SCREENS {
                let [_, lighting, reflections, _, _, _] = timestamps.frame_times(
                    &gpu,
                    &assets.assets,
                    (&mut sprites, &mut tonemap),
                    &mut world,
                    &PostProcess::default(),
                    size,
                );
                let (width, height) = size;
                let pillared = if pillars { ", with pillars" } else { "" };
                println!(
                    "{width}×{height}, floor {name}{pillared}: lighting {lighting:.1} µs, \
                     reflections {reflections:.1} µs",
                );
            }
        }
    }
}

/// Spawns a pillar of `pillar` every `PILLAR_SPACING` tiles of the level of the frames measured,
/// along each axis.
fn spawn_pillars(world: &mut World, pillar: Handle<Image>) {
    for x in (0..FRAME_LEVEL_SIDE).step_by(PILLAR_SPACING as usize) {
        for y in (0..FRAME_LEVEL_SIDE).step_by(PILLAR_SPACING as usize) {
            let placement = Placement::grid(x, y, 0);
            world.spawn((
                Position::new(placement.position()),
                Sprite::new(pillar, placement).with_anchor(Vec2::new(0.5, 1.0)),
            ));
        }
    }
}

/// The numbers of point lights of reach 4 whose shadows are measured.
const SHADOW_LIGHT_COUNTS: [u32; 3] = [16, 64, 256];

#[test]
#[ignore = "a measure on the GPU: run it in release, as the documentation of the module says"]
fn draw_shadows() {
    let gpu = Gpu::timed();
    let mut assets = TestAssets::new();
    assets.write("floor.png", 128, 64, [128, 128, 128, 255]);
    assets.write("pillar.png", 64, 192, [200, 60, 40, 255]);
    let floor = assets.load("floor.png");
    let pillar = assets.load("pillar.png");
    let mut sprites = gpu.sprite_pass(RenderConfig::new(projection()));
    let mut tonemap = TonemapPass::new(gpu.device(), OUTPUT_FORMAT);
    let timestamps = Timestamps::new(gpu.device(), gpu.queue());
    let camera = Placement::grid(FRAME_LEVEL_SIDE / 2, FRAME_LEVEL_SIDE / 2, 0).position();
    let sun = Light::directional([255, 240, 220], 1.0, Vec3::new(1.0, 0.5, -1.0));

    for size in SCREENS {
        let (width, height) = size;
        for shadows in [false, true] {
            let cast = if shadows { "with" } else { "without" };
            let mut measure = |what: &str, world: &mut World| {
                spawn_pillars(world, pillar);
                index_positions(world);
                let [_, lighting, _, _, _, _] = timestamps.frame_times(
                    &gpu,
                    &assets.assets,
                    (&mut sprites, &mut tonemap),
                    world,
                    &PostProcess::default(),
                    size,
                );
                println!("{width}×{height}, {what}, {cast} shadows: lighting {lighting:.1} µs");
            };
            let mut world = level(FRAME_LEVEL_SIDE, floor);
            world.spawn(sun.with_shadows(shadows));
            measure("the sun", &mut world);
            for count in SHADOW_LIGHT_COUNTS {
                let mut world = level(FRAME_LEVEL_SIDE, floor);
                spawn_lights(&mut world, (count, LIGHT_REACHES[0], shadows), camera, size);
                measure(&format!("{count} lights of reach 4"), &mut world);
            }
        }
    }
}
