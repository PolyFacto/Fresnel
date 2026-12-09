//! Time of the sprite preparation of a frame (the presentation system `render.sprites`: gathering the sprites
//! at their interpolated position, sorting them from the farthest to the nearest, cutting the batches), at
//! 10,000 and 100,000 sprites, on one worker and on every worker. The GPU is not involved.
//!
//! ```text
//! cargo bench -p fresnel_render --bench sprite_prepare
//! ```
//!
//! The sprites are scattered over a square of ground, seen in 2:1 dimetric, a third of them with one texture and
//! the rest with another. Each frame of the measure runs no tick, only the presentation: the renderer's
//! systems alone.
//!
//! - `1 worker/<sprites>`: on a job system with a single worker, everything runs in sequence.
//! - `all workers/<sprites>`: on a job system with one worker per logical CPU.
//!
//! The group `animated sprite prepare` measures the same with animated sprites, of a packed sprite of 8
//! directions and 2 animations of 16 frames, loaded from files written under Cargo's temporary directory: each
//! frame also advances their animation (`render.animate`) and picks the image of each.
//!
//! Criterion also reports the throughput, in sprites prepared per second.

use std::hint::black_box;
use std::num::NonZeroUsize;
use std::time::Duration;

use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::thread;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use fresnel_app::{App, AppSettings, Position};
use fresnel_assets::{Assets, PackedSprite, VirtualFileSystem, VirtualPath};
use fresnel_core::math::{Vec2, Vec3};
use fresnel_jobs::JobSystem;
use fresnel_render::{AnimatedSprite, Sprite, Texture, add_render_systems};

/// Sprites per frame: the scale of the games targeted, then ten times more.
const SPRITE_COUNTS: [u32; 2] = [10_000, 100_000];
/// Seed of the app; nothing in the benchmark is random.
const SEED: u64 = 0;
/// Side of the square of ground the sprites stand on, in meters.
const GROUND_SIDE_M: f32 = 100.0;
/// A prime step, to scatter the sprites over the ground in no particular order.
const SCATTER_STEP: u32 = 7_919;
/// One sprite out of this many has the second texture, or plays the second animation.
const SECOND_TEXTURE_EVERY: u32 = 3;

/// Directions, animations and frames per animation of the packed sprite: those of the test model's walk.
const DIRECTIONS: u32 = 8;
const ANIMATIONS: [&str; 2] = ["idle", "walk"];
const FRAMES: u32 = 16;
/// Frame rate of its animations.
const FRAMES_PER_SECOND: f32 = 24.0;
/// Side of its frames, and of its page, which holds all of them side by side, in pixels.
const FRAME_SIDE_PX: u32 = 4;
/// A frame of 60 Hz: the animated sprites advance by it each measured frame.
const FRAME_60_HZ: Duration = Duration::from_micros(16_667);
/// Where the packed sprite lies in its content.
const DESCRIPTION: &str = "sprites/bench/sprite.ron";

/// Where the sprite of index `index` of `count` stands: scattered over the ground in no particular order.
fn scattered(index: u32, count: u32) -> Vec3 {
    let scattered = (index * SCATTER_STEP % count) as f32 / count as f32;
    Vec3::new(scattered, index as f32 / count as f32, 0.0) * GROUND_SIDE_M
}

/// An app with the renderer's systems and `count` sprites standing still.
fn app(count: u32) -> App {
    let mut app = App::new(AppSettings::new(SEED));
    let mut textures = Assets::new();
    let pixel = || Texture::from_fn(1, 1, |_, _| [255; 4]).expect("one pixel fits");
    let ids = [textures.add(pixel()), textures.add(pixel())];
    app.world_mut().insert_resource(textures);
    for index in 0..count {
        let texture = ids[usize::from(index % SECOND_TEXTURE_EVERY == 0)];
        app.world_mut().spawn((
            Position::new(scattered(index, count)),
            Sprite::new(texture, Vec2::ONE),
        ));
    }
    add_render_systems(&mut app);
    app
}

/// Writes the packed sprite and its page into the directory `root`: every frame of every direction and animation
/// side by side on one page.
fn write_packed_sprite(root: &Path) {
    let directory = root.join("sprites/bench");
    fs::create_dir_all(&directory).expect("the benchmark's content can be written");
    let frames_per_page = DIRECTIONS * FRAMES * ANIMATIONS.len() as u32;
    let page_width = frames_per_page * FRAME_SIDE_PX;
    let mut description = format!(
        "PackedSprite(page_sizes_px: [({page_width}, {FRAME_SIDE_PX})], depth_range_m: (-1.0, 1.0), \
         directions: {DIRECTIONS}, animations: ["
    );
    let mut slot = 0;
    for name in ANIMATIONS {
        let _ = write!(
            description,
            "(name: \"{name}\", frames_per_second: {FRAMES_PER_SECOND:?}, frames: ["
        );
        for _ in 0..DIRECTIONS {
            description.push('[');
            for _ in 0..FRAMES {
                let _ = write!(
                    description,
                    "(page: 0, position_px: ({}, 0), size_px: ({FRAME_SIDE_PX}, {FRAME_SIDE_PX}), \
                     anchor_px: (2, 4)),",
                    slot * FRAME_SIDE_PX
                );
                slot += 1;
            }
            description.push_str("],");
        }
        description.push_str("]),");
    }
    description.push_str("])");
    fs::write(directory.join("sprite.ron"), description)
        .expect("the benchmark's content can be written");

    let mut page = Vec::new();
    let mut encoder = png::Encoder::new(&mut page, page_width, FRAME_SIDE_PX);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().expect("the page is a valid PNG");
    let pixels = vec![u8::MAX; (page_width * FRAME_SIDE_PX * 4) as usize];
    writer
        .write_image_data(&pixels)
        .expect("the page is a valid PNG");
    writer.finish().expect("the page is a valid PNG");
    fs::write(directory.join("albedo_0.png"), page)
        .expect("the benchmark's content can be written");
}

/// An app with the renderer's systems and `count` animated sprites standing still, facing every way, their
/// packed sprite loaded from `content`.
fn animated_app(count: u32, content: &Path, jobs: &JobSystem) -> App {
    let mut app = App::new(AppSettings::new(SEED));
    let mut files = VirtualFileSystem::new();
    files
        .mount_directory("bench", content)
        .expect("the benchmark's content can be mounted");
    let mut sprites = Assets::<PackedSprite>::new();
    let sprite = sprites.load(
        &files,
        &VirtualPath::new(DESCRIPTION).expect("the path is valid"),
    );
    app.world_mut().insert_resource(files);
    app.world_mut().insert_resource(sprites);
    for index in 0..count {
        let animation = ANIMATIONS[usize::from(index % SECOND_TEXTURE_EVERY == 0)];
        let mut looks = AnimatedSprite::new(sprite, animation);
        looks.heading = index as f32;
        app.world_mut()
            .spawn((Position::new(scattered(index, count)), looks));
    }
    add_render_systems(&mut app);
    while app
        .world()
        .resource::<Assets<PackedSprite>>()
        .is_some_and(|sprites| sprites.pending() > 0)
    {
        app.frame(Duration::ZERO, jobs)
            .expect("the renderer's systems have their resources");
        thread::yield_now();
    }
    app
}

/// Measures, in `group`, frames of the app `make(count, jobs)` lasting `frame`, for each count and job system.
fn measure(
    criterion: &mut Criterion,
    group: &str,
    frame: Duration,
    make: impl Fn(u32, &JobSystem) -> App,
) {
    let single = JobSystem::with_worker_count(NonZeroUsize::MIN)
        .expect("the benchmark machine can create threads");
    let every = JobSystem::new().expect("the benchmark machine can create threads");
    let mut group = criterion.benchmark_group(group);
    for count in SPRITE_COUNTS {
        group.throughput(Throughput::Elements(u64::from(count)));
        for (workers, jobs) in [("1 worker", &single), ("all workers", &every)] {
            let mut app = make(count, jobs);
            group.bench_function(BenchmarkId::new(workers, count), |bencher| {
                bencher.iter(|| {
                    black_box(&mut app)
                        .frame(frame, jobs)
                        .expect("the renderer's systems have their resources");
                });
            });
        }
    }
    group.finish();
}

fn sprite_prepare(criterion: &mut Criterion) {
    measure(criterion, "sprite prepare", Duration::ZERO, |count, _| {
        app(count)
    });
}

fn animated_sprite_prepare(criterion: &mut Criterion) {
    let content = Path::new(env!("CARGO_TARGET_TMPDIR")).join("animated_sprite_prepare");
    write_packed_sprite(&content);
    measure(
        criterion,
        "animated sprite prepare",
        FRAME_60_HZ,
        |count, jobs| animated_app(count, &content, jobs),
    );
}

criterion_group!(benches, sprite_prepare, animated_sprite_prepare);
criterion_main!(benches);
