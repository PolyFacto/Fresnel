//! Time of a tick of the ball at the strongest shot, by number of substeps.
//!
//! ```text
//! cargo bench -p fresnel_physics --bench ball
//! ```
//!
//! - `ball/tick/<substeps>`: one tick (1/60 s) of a ball rolling at 3.5 m/s, the strongest shot of the mini golf
//!   kit demo, along the test hole's straight piece towards its slope, with the tests' ball and surfaces
//!   (`tests/ball/content`), cut into 1, 2, 4 and 8 substeps. Each substep looks for the surface the ball rolls
//!   on and sweeps its move.
//! - `ball/tick_at_rest`: a tick of a ball at rest, which does nothing: the baseline.

#[path = "../tests/ball/content.rs"]
mod content;
#[path = "../tests/static_world/kit.rs"]
mod kit;

use std::hint::black_box;
use std::num::NonZeroU32;

use criterion::{Criterion, criterion_group, criterion_main};
use fresnel_core::math::Vec3;
use fresnel_physics::{Ball, BallEvent, BallTuning};
use kit::{BALL_RADIUS_M, FELT_M, Kit};

/// Speed of the strongest shot of the mini golf kit demo, in meters per second.
const SHOT_SPEED_M_PER_S: f32 = 3.5;
/// Where the ball starts: on the straight piece's felt, past the tee, heading north.
const START_Y_M: f32 = 0.6;
/// Ticks the ball rolls before it is measured: it rolls on the felt, its skid well under way.
const WARM_UP_TICKS: usize = 6;

fn ticks(c: &mut Criterion) {
    let kit = Kit::load();
    let world = kit.world(&kit::hole());
    let mut group = c.benchmark_group("ball");
    for substeps in [1, 2, 4, 8] {
        let mut settings = content::settings();
        settings.substeps = NonZeroU32::new(substeps).expect("substeps are not zero");
        let tuning = BallTuning::new(settings, &content::surfaces(), &world);
        let mut ball = Ball::new();
        ball.shoot(Vec3::new(0.0, SHOT_SPEED_M_PER_S, 0.0));
        let mut center = Vec3::new(0.0, START_Y_M, FELT_M + BALL_RADIUS_M);
        for _ in 0..WARM_UP_TICKS {
            ball.advance(
                &mut center,
                &world,
                &tuning,
                content::TICK_SECS,
                &mut |_| {},
            );
        }
        group.bench_function(format!("tick/{substeps}"), |b| {
            b.iter(|| {
                let (mut ball, mut center) = black_box((ball, center));
                ball.advance(
                    &mut center,
                    &world,
                    &tuning,
                    content::TICK_SECS,
                    &mut |event| {
                        black_box(event);
                    },
                );
                black_box((ball, center))
            });
        });
    }
    let tuning = BallTuning::new(content::settings(), &content::surfaces(), &world);
    let mut ball = Ball::new();
    let mut center = Vec3::new(0.0, START_Y_M, FELT_M + BALL_RADIUS_M);
    while !ball.is_at_rest() {
        ball.advance(
            &mut center,
            &world,
            &tuning,
            content::TICK_SECS,
            &mut |_: BallEvent| {},
        );
    }
    group.bench_function("tick_at_rest", |b| {
        b.iter(|| {
            let (mut ball, mut center) = black_box((ball, center));
            ball.advance(
                &mut center,
                &world,
                &tuning,
                content::TICK_SECS,
                &mut |event| {
                    black_box(event);
                },
            );
            black_box((ball, center))
        });
    });
    group.finish();
}

criterion_group!(benches, ticks);
criterion_main!(benches);
