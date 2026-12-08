//! Schedule demo: a game-like frame of systems, on one worker and on every worker, with a timeline of when each
//! system ran.
//!
//! Run with `cargo run -p fresnel_ecs --example schedule_demo --release --features profiling`.
//!
//! A horde of enemies roams an arena. Each frame, one stage runs six systems:
//!
//! | System | Reads | Writes |
//! |---|---|---|
//! | `ai.steer` | `Position` | `Velocity` |
//! | `ai.perceive` | `Position` | `Perception` |
//! | `combat.burn` | `Burning`, `SimTime` | `Health` |
//! | `physics.move` | `Velocity`, `SimTime` | `Position` |
//! | `animation.advance` | `Velocity`, `SimTime` | `Animation` |
//! | `combat.deaths` | `Health` | `Stats`, commands (despawn, respawn) |
//!
//! The two AI systems are the heaviest: they also split their own loop over the workers (`par_for_each_mut`),
//! since a frame never ends before its longest system.
//!
//! Nobody writes the order: the schedule derives it from the parameters. `physics.move` waits for both AI
//! systems (they read `Position`, which it writes); `animation.advance` waits for `ai.steer` (it reads
//! `Velocity`); `combat.deaths` waits for `combat.burn`. Everything else runs in parallel. The demo prints the
//! frame time on one worker and on every worker, then a timeline of the last frame.

#![allow(
    clippy::print_stdout,
    reason = "the demo prints its report on standard output"
)]

use std::f32::consts::TAU;
use std::num::NonZeroUsize;
use std::time::{Duration, Instant};

use fresnel_core::profile::{FrameProfile, ZoneRecord, collect_frame};
use fresnel_ecs::{Commands, Component, Entity, Query, Res, ResMut, Resource, Schedule, World};
use fresnel_jobs::JobSystem;

/// Enemies in the arena.
const ENEMY_COUNT: usize = 20_000;
/// One enemy in this many burns.
const BURNING_ONE_IN: usize = 4;
/// Side of the square arena, in meters.
const ARENA_SIDE_M: f32 = 500.0;
/// Speed of the enemies, in meters per second.
const ENEMY_SPEED_M_PER_S: f32 = 3.0;
/// Health of a newly spawned enemy.
const FULL_HEALTH: f32 = 100.0;
/// Initial health is spread over this many levels, so that burning enemies die over many frames.
const HEALTH_LEVELS: u32 = 20;
/// Multipliers spreading the enemies over the arena by seed, in meters.
const SPREAD_X_M: f32 = 7.31;
const SPREAD_Y_M: f32 = 3.17;
/// How far ahead (along x, and back along y) an enemy looks, in meters.
const LOOK_AHEAD_M: f32 = 1.0;
/// Health a burning enemy loses per second.
const BURN_DAMAGE_PER_S: f32 = 400.0;
/// Time step of the simulation: one frame at 60 Hz.
const TIME_STEP_SECS: f32 = 1.0 / 60.0;
/// Layers of the flow field the enemies follow: the cost of steering and perceiving.
const FLOW_LAYERS: u32 = 12;
/// Spatial frequency of the flow field's first layer, in radians per meter.
const FLOW_BASE_FREQUENCY_PER_M: f32 = 0.013;
/// Enemies per batch of the AI systems' parallel loops: a few tens of microseconds of work each.
const HEAVY_BATCH_LEN: usize = 256;
/// Animation frames per meter walked.
const FRAMES_PER_M: f32 = 2.0;
/// Frames of the walk cycle.
const WALK_FRAME_COUNT: f32 = 8.0;
/// Frames timed per mode; the report shows the fastest, the least disturbed by the rest of the system.
const FRAME_COUNT: u32 = 20;
/// Width of the timeline, in characters.
const TIMELINE_WIDTH: usize = 60;
/// The stage's name, which is also its profiling zone.
const STAGE: &str = "gameplay.simulation";
/// The systems' names, in the order the timeline shows them.
const SYSTEMS: [&str; 6] = [
    "ai.steer",
    "ai.perceive",
    "combat.burn",
    "physics.move",
    "animation.advance",
    "combat.deaths",
];
/// The profiling zone in which the stage applies its commands.
const COMMANDS_ZONE: &str = "ecs.commands";
/// Microseconds in a second, for the report.
const MICROS_PER_SEC: f64 = 1e6;
/// Nanoseconds in a microsecond, for the report.
const NANOS_PER_MICRO: f64 = 1e3;

#[derive(Clone, Copy)]
struct Position {
    x_m: f32,
    y_m: f32,
}
impl Component for Position {}

#[derive(Clone, Copy)]
struct Velocity {
    x_m_per_s: f32,
    y_m_per_s: f32,
}
impl Component for Velocity {}

/// How threatening the enemy's surroundings look to it, in `[-1, 1]`.
struct Perception(f32);
impl Component for Perception {}

struct Health(f32);
impl Component for Health {}

/// Tag: the enemy loses health over time.
struct Burning;
impl Component for Burning {}

/// Frame of the walk cycle.
struct Animation {
    frame: f32,
}
impl Component for Animation {}

struct SimTime {
    dt_secs: f32,
}
impl Resource for SimTime {}

#[derive(Default)]
struct Stats {
    deaths: usize,
}
impl Resource for Stats {}

/// A flow field over the arena: a sum of [`FLOW_LAYERS`] waves, in `[-1, 1]`-ish.
fn flow(position: Position) -> f32 {
    (0..FLOW_LAYERS)
        .map(|layer| {
            let frequency = FLOW_BASE_FREQUENCY_PER_M * (layer + 1) as f32;
            (position.x_m * frequency).sin() * (position.y_m * frequency).cos() / (layer + 1) as f32
        })
        .sum()
}

fn steer(mut enemies: Query<(&Position, &mut Velocity)>, jobs: &JobSystem) {
    enemies.par_for_each_mut(jobs, HEAVY_BATCH_LEN, |(position, velocity)| {
        let heading = flow(*position) * TAU;
        velocity.x_m_per_s = heading.cos() * ENEMY_SPEED_M_PER_S;
        velocity.y_m_per_s = heading.sin() * ENEMY_SPEED_M_PER_S;
    });
}

fn perceive(mut enemies: Query<(&Position, &mut Perception)>, jobs: &JobSystem) {
    enemies.par_for_each_mut(jobs, HEAVY_BATCH_LEN, |(position, perception)| {
        let ahead = Position {
            x_m: position.x_m + LOOK_AHEAD_M,
            y_m: position.y_m - LOOK_AHEAD_M,
        };
        perception.0 = (flow(ahead) - flow(*position)).clamp(-1.0, 1.0);
    });
}

fn burn(mut burning: Query<(&mut Health, &Burning)>, time: Res<SimTime>) {
    for (health, _) in burning.iter_mut() {
        health.0 -= BURN_DAMAGE_PER_S * time.dt_secs;
    }
}

fn move_enemies(mut enemies: Query<(&mut Position, &Velocity)>, time: Res<SimTime>) {
    for (position, velocity) in enemies.iter_mut() {
        position.x_m = (position.x_m + velocity.x_m_per_s * time.dt_secs).rem_euclid(ARENA_SIDE_M);
        position.y_m = (position.y_m + velocity.y_m_per_s * time.dt_secs).rem_euclid(ARENA_SIDE_M);
    }
}

fn animate(mut walkers: Query<(&mut Animation, &Velocity)>, time: Res<SimTime>) {
    for (animation, velocity) in walkers.iter_mut() {
        let speed = velocity.x_m_per_s.hypot(velocity.y_m_per_s);
        animation.frame =
            (animation.frame + speed * time.dt_secs * FRAMES_PER_M).rem_euclid(WALK_FRAME_COUNT);
    }
}

fn deaths(enemies: Query<(Entity, &Health)>, mut stats: ResMut<Stats>, mut commands: Commands) {
    for (entity, health) in enemies.iter() {
        if health.0 <= 0.0 {
            stats.deaths += 1;
            commands.despawn(entity);
            let seed = u32::try_from(stats.deaths).unwrap_or_default();
            commands.spawn(burning(enemy(seed)));
        }
    }
}

/// The components of an enemy.
type Enemy = (Position, Velocity, Perception, Health, Animation);

/// A new enemy, placed and given its health after `seed`.
fn enemy(seed: u32) -> Enemy {
    let along = seed as f32;
    let health_level = (seed % HEALTH_LEVELS + 1) as f32 / HEALTH_LEVELS as f32;
    (
        Position {
            x_m: (along * SPREAD_X_M).rem_euclid(ARENA_SIDE_M),
            y_m: (along * SPREAD_Y_M).rem_euclid(ARENA_SIDE_M),
        },
        Velocity {
            x_m_per_s: 0.0,
            y_m_per_s: 0.0,
        },
        Perception(0.0),
        Health(FULL_HEALTH * health_level),
        Animation { frame: 0.0 },
    )
}

/// `enemy`, set on fire.
fn burning(
    (position, velocity, perception, health, animation): Enemy,
) -> (Position, Velocity, Perception, Health, Animation, Burning) {
    (position, velocity, perception, health, animation, Burning)
}

/// A world with [`ENEMY_COUNT`] enemies, one in [`BURNING_ONE_IN`] burning, and the simulation's resources.
fn arena() -> World {
    let mut world = World::new();
    world.insert_resource(SimTime {
        dt_secs: TIME_STEP_SECS,
    });
    world.insert_resource(Stats::default());
    for index in 0..ENEMY_COUNT {
        let seed = u32::try_from(index).expect("the demo's enemies fit in 32 bits");
        if index % BURNING_ONE_IN == 0 {
            world.spawn(burning(enemy(seed)));
        } else {
            world.spawn(enemy(seed));
        }
    }
    world
}

/// The frame's schedule, for `world`: the systems in no particular order, as a game would add them.
fn frame_schedule(world: &mut World) -> Schedule {
    let mut schedule = Schedule::new();
    let stage = schedule.add_stage(STAGE);
    schedule.add_system(world, stage, SYSTEMS[0], steer);
    schedule.add_system(world, stage, SYSTEMS[1], perceive);
    schedule.add_system(world, stage, SYSTEMS[2], burn);
    schedule.add_system(world, stage, SYSTEMS[3], move_enemies);
    schedule.add_system(world, stage, SYSTEMS[4], animate);
    schedule.add_system(world, stage, SYSTEMS[5], deaths);
    schedule
}

/// Runs [`FRAME_COUNT`] frames and returns the fastest duration.
fn fastest(schedule: &mut Schedule, world: &mut World, jobs: &JobSystem) -> Duration {
    (0..FRAME_COUNT)
        .map(|_| {
            let start = Instant::now();
            schedule
                .run(world, jobs)
                .expect("the world holds the simulation's resources");
            start.elapsed()
        })
        .min()
        .unwrap_or_default()
}

/// Every zone of `frame`, with the label of the thread that recorded it.
fn zones(frame: &FrameProfile) -> impl Iterator<Item = (&str, &ZoneRecord)> {
    frame.threads().iter().flat_map(|thread| {
        thread
            .zones()
            .iter()
            .map(move |zone| (thread.label(), zone))
    })
}

/// Prints one line of the timeline: `zone` as a bar within the stage's span.
fn print_bar(name: &str, thread: &str, zone: &ZoneRecord, stage: &ZoneRecord) {
    let to_column = |nanos: u64| {
        let fraction = nanos as f64 / stage.duration_nanos().max(1) as f64;
        (fraction * TIMELINE_WIDTH as f64) as usize
    };
    let offset_nanos = zone.start_nanos().saturating_sub(stage.start_nanos());
    let start = to_column(offset_nanos).min(TIMELINE_WIDTH - 1);
    let end = to_column(offset_nanos + zone.duration_nanos()).clamp(start + 1, TIMELINE_WIDTH);
    let bar = format!("{}{}", " ".repeat(start), "#".repeat(end - start));
    println!(
        "  {name:<18} |{bar:<TIMELINE_WIDTH$}| {:>6.0} µs  {thread}",
        zone.duration_nanos() as f64 / NANOS_PER_MICRO
    );
}

fn print_timeline(frame: &FrameProfile) {
    let Some((_, stage)) = zones(frame).find(|(_, zone)| zone.name() == STAGE) else {
        println!("No stage zone recorded: run with --features profiling.");
        return;
    };
    println!(
        "Timeline of the last frame on every worker ({:.0} µs from left to right):",
        stage.duration_nanos() as f64 / NANOS_PER_MICRO
    );
    for name in SYSTEMS.into_iter().chain([COMMANDS_ZONE]) {
        if let Some((thread, zone)) = zones(frame).find(|(_, zone)| zone.name() == name) {
            print_bar(name, thread, zone, stage);
        }
    }
}

fn print_mode(name: &str, duration: Duration, single: Duration) {
    let speed_up = single.as_secs_f64() / duration.as_secs_f64();
    println!(
        "  {name:<12} {:>8.0} µs   x{speed_up:.1}",
        duration.as_secs_f64() * MICROS_PER_SEC
    );
}

fn main() {
    let jobs = JobSystem::new().expect("the OS can create the worker threads");
    let single =
        JobSystem::with_worker_count(NonZeroUsize::MIN).expect("the OS can create a worker thread");
    let mut world = arena();
    let mut schedule = frame_schedule(&mut world);
    println!(
        "{ENEMY_COUNT} enemies, {} systems, fastest of {FRAME_COUNT} frames:",
        SYSTEMS.len()
    );
    let one_worker = fastest(&mut schedule, &mut world, &single);
    print_mode("1 worker", one_worker, one_worker);
    let every_worker = fastest(&mut schedule, &mut world, &jobs);
    print_mode(
        &format!("{} workers", jobs.worker_count()),
        every_worker,
        one_worker,
    );

    let mut profile = FrameProfile::new();
    collect_frame(&mut profile);
    schedule
        .run(&mut world, &jobs)
        .expect("the world holds the simulation's resources");
    collect_frame(&mut profile);
    println!();
    print_timeline(&profile);

    let deaths = world.resource::<Stats>().map_or(0, |stats| stats.deaths);
    println!();
    println!(
        "{deaths} enemies burned to death and respawned; {} alive.",
        world.len()
    );
}
