//! Runs a small simulation one fixed tick at a time: systems running in parallel on the ECS,
//! profiled and logged.
//!
//! Run it with `cargo run -p fresnel_ecs --example tick --features fresnel_profile/tracy`, as
//! described in `docs/engine/procedures/ecs.md`. The log file is written to the
//! `fresnel_ecs_example` folder of the temporary folder of the system.

use std::env;
use std::thread;
use std::time::Instant;

use fresnel_ecs::{
    Component, Query, Res, ResMut, Resource, Schedule, TICK_DURATION, TICK_RATE_HZ, World,
};
use fresnel_jobs::{JobConfig, JobSystem};

const BALL_COUNT: u16 = 20_000;
const RUN_SECONDS: u32 = 3;
const TICK_COUNT: u32 = RUN_SECONDS * TICK_RATE_HZ;
const GRAVITY_TILES_PER_S2: f32 = 9.8;
const START_HEIGHT_TILES: f32 = 4.0;
/// How much of its speed a ball keeps when it bounces.
const BOUNCE_RESTITUTION: f32 = 0.8;
const MAX_HEALTH: f32 = 100.0;
const REGENERATION_PER_S: f32 = 5.0;

struct Position {
    x: f32,
    y: f32,
    z: f32,
}
impl Component for Position {}

struct Velocity {
    x: f32,
    y: f32,
    z: f32,
}
impl Component for Velocity {}

struct Health(f32);
impl Component for Health {}

struct Gravity(f32);
impl Resource for Gravity {}

/// The number of the current tick.
struct Tick(u64);
impl Resource for Tick {}

fn apply_gravity(mut query: Query<&mut Velocity>, gravity: Res<Gravity>) {
    let dv = gravity.0 * TICK_DURATION.as_secs_f32();
    for velocity in &mut query {
        velocity.z -= dv;
    }
}

fn apply_velocity(mut query: Query<(&mut Position, &Velocity)>) {
    let dt = TICK_DURATION.as_secs_f32();
    for (position, velocity) in &mut query {
        position.x += velocity.x * dt;
        position.y += velocity.y * dt;
        position.z += velocity.z * dt;
    }
}

fn bounce_on_ground(mut query: Query<(&mut Position, &mut Velocity)>) {
    for (position, velocity) in &mut query {
        if position.z < 0.0 {
            position.z = -position.z;
            velocity.z = -velocity.z * BOUNCE_RESTITUTION;
        }
    }
}

fn regenerate(mut query: Query<&mut Health>) {
    let regeneration = REGENERATION_PER_S * TICK_DURATION.as_secs_f32();
    for health in &mut query {
        health.0 = (health.0 + regeneration).min(MAX_HEALTH);
    }
}

fn count_ticks(mut tick: ResMut<Tick>) {
    tick.0 += 1;
}

fn log_progress(world: &mut World) {
    let tick = world.resource::<Tick>().map_or(0, |tick| tick.0);
    if tick.is_multiple_of(u64::from(TICK_RATE_HZ)) {
        let height = world
            .query::<&Position>()
            .map(|position| position.z)
            .sum::<f32>()
            / f32::from(BALL_COUNT);
        fresnel_log::info!("tick {tick}: mean height {height:.2} tiles");
    }
}

fn main() {
    let directory = env::temp_dir().join("fresnel_ecs_example");
    let config = fresnel_log::Config::new(&directory, "tick", env!("CARGO_PKG_VERSION"));
    fresnel_log::init(config).expect("the logs should start");
    fresnel_profile::set_thread_name("main");
    let jobs = JobSystem::new(JobConfig::default()).expect("the worker threads start");
    fresnel_log::info!(
        "{BALL_COUNT} balls, {TICK_COUNT} ticks at {TICK_RATE_HZ} Hz, on {} workers",
        jobs.worker_count()
    );

    let mut world = World::new();
    world.insert_resource(Gravity(GRAVITY_TILES_PER_S2));
    world.insert_resource(Tick(0));
    for index in 0..BALL_COUNT {
        let offset = f32::from(index);
        world.spawn((
            Position {
                x: offset,
                y: 0.0,
                z: START_HEIGHT_TILES,
            },
            Velocity {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            Health(offset % MAX_HEALTH),
        ));
    }

    // `regenerate` and `count_ticks` conflict with no other system: they run in parallel with the
    // others. `apply_velocity` waits for `apply_gravity`, and `bounce_on_ground` for both.
    let mut tick = Schedule::new();
    tick.add_system(apply_gravity)
        .add_system(apply_velocity)
        .add_system(bounce_on_ground)
        .add_system(regenerate)
        .add_system(count_ticks)
        .add_system(log_progress);

    let mut next_tick = Instant::now();
    for _ in 0..TICK_COUNT {
        tick.run(&mut world, &jobs);
        fresnel_profile::mark_frame();
        next_tick += TICK_DURATION;
        thread::sleep(next_tick.saturating_duration_since(Instant::now()));
    }
    fresnel_log::info!("logs written to {}", directory.display());
    fresnel_log::flush();
}
