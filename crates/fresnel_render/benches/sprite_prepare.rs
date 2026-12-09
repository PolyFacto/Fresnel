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
//! Criterion also reports the throughput, in sprites prepared per second.

use std::hint::black_box;
use std::num::NonZeroUsize;
use std::time::Duration;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use fresnel_app::{App, AppSettings, Position};
use fresnel_assets::Assets;
use fresnel_core::math::{Vec2, Vec3};
use fresnel_jobs::JobSystem;
use fresnel_render::{Sprite, Texture, add_render_systems};

/// Sprites per frame: the scale of the games targeted, then ten times more.
const SPRITE_COUNTS: [u32; 2] = [10_000, 100_000];
/// Seed of the app; nothing in the benchmark is random.
const SEED: u64 = 0;
/// Side of the square of ground the sprites stand on, in meters.
const GROUND_SIDE_M: f32 = 100.0;
/// A prime step, to scatter the sprites over the ground in no particular order.
const SCATTER_STEP: u32 = 7_919;
/// One sprite out of this many has the second texture.
const SECOND_TEXTURE_EVERY: u32 = 3;

/// An app with the renderer's systems and `count` sprites standing still.
fn app(count: u32) -> App {
    let mut app = App::new(AppSettings::new(SEED));
    let mut textures = Assets::new();
    let pixel = || Texture::from_fn(1, 1, |_, _| [255; 4]).expect("one pixel fits");
    let ids = [textures.add(pixel()), textures.add(pixel())];
    app.world_mut().insert_resource(textures);
    for index in 0..count {
        let scattered = (index * SCATTER_STEP % count) as f32 / count as f32;
        let at = Vec3::new(scattered, index as f32 / count as f32, 0.0) * GROUND_SIDE_M;
        let texture = ids[usize::from(index % SECOND_TEXTURE_EVERY == 0)];
        app.world_mut()
            .spawn((Position::new(at), Sprite::new(texture, Vec2::ONE)));
    }
    add_render_systems(&mut app);
    app
}

fn sprite_prepare(criterion: &mut Criterion) {
    let single = JobSystem::with_worker_count(NonZeroUsize::MIN)
        .expect("the benchmark machine can create threads");
    let every = JobSystem::new().expect("the benchmark machine can create threads");
    let mut group = criterion.benchmark_group("sprite prepare");
    for count in SPRITE_COUNTS {
        group.throughput(Throughput::Elements(u64::from(count)));
        for (workers, jobs) in [("1 worker", &single), ("all workers", &every)] {
            let mut app = app(count);
            group.bench_function(BenchmarkId::new(workers, count), |bencher| {
                bencher.iter(|| {
                    black_box(&mut app)
                        .frame(Duration::ZERO, jobs)
                        .expect("the renderer's systems have their resources");
                });
            });
        }
    }
    group.finish();
}

criterion_group!(benches, sprite_prepare);
criterion_main!(benches);
