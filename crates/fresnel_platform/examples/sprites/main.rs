//! Sprite demo: thousands of creatures wandering an arena among stone pillars, drawn by the batched sprite
//! renderer, with the sprites, draw calls and timings of the frame logged every few seconds.
//!
//! The creatures move in the simulation, at 60 ticks per second; the renderer draws them between two ticks, so
//! their motion must look smooth at any frame rate. The camera drifts slowly around the arena: the pillars
//! stand still in the world and must not shimmer. Nearer sprites cover farther ones.
//!
//! Run with `cargo run -p fresnel_platform --example sprites --features profiling --release [-- <creatures>
//! [<max FPS>]]`: 5,000 creatures by default; a frame rate limit turns VSync off and caps the frames per second
//! (try 30, 144, and a limit above the display's refresh rate).
//!
//! The textures are PNG files of `examples/sprites/content`, read through the virtual file system and loaded in
//! the background: the log says how long loading them took. The creatures share one texture, an atlas, and the
//! pillars another: the draw calls are the runs of sprites sharing a texture from the farthest to the nearest,
//! about two per pillar on screen and one more.
//!
//! The camera's angle comes from the demo's project settings, `examples/sprites/project.ron`: change
//! `camera_elevation_deg` (60 looks steeply down at the arena) and run the demo again.
//!
//! A signpost stands at each corner of the arena, but its image, `sprites/signpost.png`, is missing on purpose:
//! the log reports it, and the signposts show the engine's magenta and black checkerboard instead.
//!
//! **Hot reload**: with the `dev` feature as well (`--features profiling,dev`), edit an image while the demo runs
//! and save it: it changes on screen a moment later. Copy an image to `sprites/signpost.png` and the signposts
//! show it; save an image that is not a valid PNG and the log reports it, while the previous image stays. Without
//! `dev`, edit them and run the demo again.
//!
//! Each report also gives the main thread's zones of the frame (CPU time; `render.acquire` includes waiting for
//! the display with VSync on) and the time the GPU spent in each render pass, measured a few frames earlier.

mod art;

use std::error::Error;
use std::f32::consts::TAU;
use std::num::NonZeroU32;

use fresnel_app::{
    App, AppSettings, FrameTime, Position, RngStream, RngStreamName, SimulationTime,
};
use fresnel_assets::Assets;
use fresnel_core::info;
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_core::math::{Vec2, Vec3};
use fresnel_core::profile::FrameProfile;
use fresnel_ecs::{Component, Query, Res, ResMut, Resource};
use fresnel_jobs::JobSystem;
use fresnel_platform::{FramePacing, LastFrameProfile, WindowSettings};
use fresnel_render::{Camera, ClearColor, Color, DebugLines, Sprite, Texture};

/// Seed of the app: where the creatures start and how they wander.
const SEED: u64 = 7;
/// Creatures when the command line does not say.
const DEFAULT_CREATURES: u32 = 5_000;

/// Half the side of the square arena, in meters, from its center at the origin.
const ARENA_HALF_SIDE_M: f32 = 12.0;
/// Speed of a creature, in meters per second.
const SPEED_M_PER_S: f32 = 1.2;
/// Chance that a creature picks a new heading in a tick.
const TURN_CHANCE_PER_TICK: f32 = 0.01;
/// Creatures per batch of the parallel movement: a few microseconds of work each.
const MOVE_BATCH_LEN: usize = 1_024;
/// Width and height of a creature, in meters.
const CREATURE_SIZE_M: Vec2 = Vec2::splat(0.6);

/// Pillars on a side of the grid of pillars.
const PILLARS_PER_SIDE: u32 = 4;
/// Width and height of a pillar, in meters.
const PILLAR_SIZE_M: Vec2 = Vec2::new(1.0, 3.0);
/// The signposts' image, missing on purpose: they show the checkerboard of textures that failed to load.
const SIGNPOST: &str = "sprites/signpost.png";
/// Width and height of a signpost, in meters.
const SIGNPOST_SIZE_M: Vec2 = Vec2::new(1.0, 2.0);

/// Distance of the camera's target from the arena's center, in meters, and seconds for it to go around.
const CAMERA_DRIFT_RADIUS_M: f32 = 2.0;
const CAMERA_DRIFT_PERIOD_SECS: f32 = 40.0;
/// Seconds of real time between two reports.
const REPORT_INTERVAL_SECS: f32 = 2.0;
/// Label of the thread the window's frames run on, whose zones the reports list.
const MAIN_THREAD: &str = "main";
/// Nanoseconds in one millisecond.
const NANOS_PER_MILLI: f64 = 1e6;

const BACKGROUND: Color = Color::new(0.02, 0.025, 0.02);
const ARENA_BORDER: Color = Color::new(0.3, 0.3, 0.25);

/// Randomness of where the creatures start, of their kinds and of their turns.
struct WanderRng;
impl RngStreamName for WanderRng {
    const NAME: &'static str = "demo.wander";
}

/// Meters per second along the ground.
struct Velocity(Vec2);
impl Component for Velocity {}

/// Seconds of real time since the start, and the frames and seconds since the last report.
#[derive(Default)]
struct DemoClock {
    secs: f32,
    frames_since_report: u32,
    secs_since_report: f32,
}
impl Resource for DemoClock {}

/// A velocity of [`SPEED_M_PER_S`] along a random heading.
fn random_velocity(rng: &mut fresnel_core::Rng) -> Velocity {
    let (sin, cos) = rng.range_f32(0.0..TAU).sin_cos();
    Velocity(Vec2::new(cos, sin) * SPEED_M_PER_S)
}

/// Turns a few creatures each tick, in sequence: they all draw from one stream.
fn wander(mut creatures: Query<&mut Velocity>, mut rng: ResMut<RngStream<WanderRng>>) {
    for velocity in creatures.iter_mut() {
        if rng.next_f32() < TURN_CHANCE_PER_TICK {
            *velocity = random_velocity(&mut rng);
        }
    }
}

/// Moves the creatures, in parallel, bouncing off the arena's sides.
fn move_creatures(
    mut creatures: Query<(&mut Position, &mut Velocity)>,
    time: Res<SimulationTime>,
    jobs: &JobSystem,
) {
    let step_secs = time.step_secs();
    creatures.par_for_each_mut(jobs, MOVE_BATCH_LEN, |(position, velocity)| {
        let mut ground = position.current.truncate() + velocity.0 * step_secs;
        for axis in 0..2 {
            if ground[axis].abs() > ARENA_HALF_SIDE_M {
                ground[axis] = ground[axis].clamp(-ARENA_HALF_SIDE_M, ARENA_HALF_SIDE_M);
                velocity.0[axis] = -velocity.0[axis];
            }
        }
        position.current = ground.extend(0.0);
    });
}

/// Moves the camera's target slowly around the arena's center: a cosmetic effect of the presentation.
fn drift_camera(time: Res<FrameTime>, mut clock: ResMut<DemoClock>, mut camera: ResMut<Camera>) {
    clock.secs += time.frame_secs();
    let (sin, cos) = (clock.secs / CAMERA_DRIFT_PERIOD_SECS * TAU).sin_cos();
    camera.target = Vec3::new(cos, sin, 0.0) * CAMERA_DRIFT_RADIUS_M;
}

/// Logs the frames per second, and the sprites, draw calls, CPU zones and GPU passes of the previous frame,
/// every few seconds.
fn report(time: Res<FrameTime>, profile: Res<LastFrameProfile>, mut clock: ResMut<DemoClock>) {
    clock.frames_since_report += 1;
    clock.secs_since_report += time.frame_secs();
    if clock.secs_since_report < REPORT_INTERVAL_SECS {
        return;
    }
    let profile = profile.profile();
    info!(
        "{:.0} FPS, {} sprites, {} draw calls",
        clock.frames_since_report as f32 / clock.secs_since_report,
        profile.counter("render.sprites").unwrap_or(0),
        profile.counter("render.draw_calls").unwrap_or(0)
    );
    info!("  CPU, main thread: {}", main_thread_zones(profile));
    info!("  GPU: {}", gpu_passes(profile));
    clock.frames_since_report = 0;
    clock.secs_since_report = 0.0;
}

/// Milliseconds, for the reports.
fn millis(nanos: u64) -> String {
    format!("{:.3} ms", nanos as f64 / NANOS_PER_MILLI)
}

/// The outermost zones of the main thread in `profile`, with their durations.
fn main_thread_zones(profile: &FrameProfile) -> String {
    let Some(main) = profile
        .threads()
        .iter()
        .find(|thread| thread.label() == MAIN_THREAD)
    else {
        return "no zone".to_owned();
    };
    let zones: Vec<String> = main
        .zones()
        .iter()
        .filter(|zone| zone.depth() == 0)
        .map(|zone| format!("{} {}", zone.name(), millis(zone.duration_nanos())))
        .collect();
    zones.join(", ")
}

/// The render passes the GPU last measured, with their durations, and the GPU time of that frame.
fn gpu_passes(profile: &FrameProfile) -> String {
    if profile.gpu_zones().is_empty() {
        return "no timings".to_owned();
    }
    let passes: Vec<String> = profile
        .gpu_zones()
        .iter()
        .map(|zone| format!("{} {}", zone.name(), millis(zone.duration_nanos())))
        .collect();
    let frame_nanos = profile.counter("render.gpu_frame_ns").unwrap_or(0);
    format!("{} (frame {})", passes.join(", "), millis(frame_nanos))
}

/// Spawns `count` creatures at random places of the arena, of random kinds, heading anywhere; the pillars, and
/// the signposts. Their textures start loading in the background.
fn populate(app: &mut App, count: u32) -> Result<(), Box<dyn Error>> {
    let content = art::content()?;
    let mut textures = Assets::<Texture>::new();
    let creatures = art::load(&mut textures, &content, art::CREATURES)?;
    let pillar = art::load(&mut textures, &content, art::PILLAR)?;
    let signpost = art::load(&mut textures, &content, SIGNPOST)?;
    let world = app.world_mut();
    world.insert_resource(textures);
    world.insert_resource(content);
    for _ in 0..count {
        let rng = &mut **world
            .resource_mut::<RngStream<WanderRng>>()
            .expect("added with the app");
        let at = Vec3::new(
            rng.range_f32(-ARENA_HALF_SIDE_M..ARENA_HALF_SIDE_M),
            rng.range_f32(-ARENA_HALF_SIDE_M..ARENA_HALF_SIDE_M),
            0.0,
        );
        let kind = rng.below(art::CREATURE_KINDS as u32) as usize;
        let velocity = random_velocity(rng);
        let sprite = Sprite {
            region: art::creature_region(kind),
            ..Sprite::new(creatures, CREATURE_SIZE_M)
        };
        world.spawn((Position::new(at), velocity, sprite));
    }
    let spacing = 2.0 * ARENA_HALF_SIDE_M / PILLARS_PER_SIDE as f32;
    for row in 0..PILLARS_PER_SIDE {
        for column in 0..PILLARS_PER_SIDE {
            let at = Vec2::new(column as f32 + 0.5, row as f32 + 0.5) * spacing - ARENA_HALF_SIDE_M;
            world.spawn((
                Position::new(at.extend(0.0)),
                Sprite::new(pillar, PILLAR_SIZE_M),
            ));
        }
    }
    for corner in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let at = Vec2::from(corner) * ARENA_HALF_SIDE_M;
        world.spawn((
            Position::new(at.extend(0.0)),
            Sprite::new(signpost, SIGNPOST_SIZE_M),
        ));
    }
    Ok(())
}

/// The arena's border, drawn once: debug lines stay until cleared.
fn arena_border() -> DebugLines {
    let mut lines = DebugLines::new();
    let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .map(|(x, y)| Vec3::new(x, y, 0.0) * ARENA_HALF_SIDE_M);
    for (index, corner) in corners.iter().enumerate() {
        lines.push(*corner, corners[(index + 1) % corners.len()], ARENA_BORDER);
    }
    lines
}

/// The pacing the command line asks for: VSync off under a frame rate limit, VSync on without one.
fn pacing(max_frame_rate: Option<NonZeroU32>) -> FramePacing {
    FramePacing {
        is_vsync_enabled: max_frame_rate.is_none(),
        max_frame_rate,
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    fresnel_core::log::init(LogConfig {
        filter: Filter::from_env_or(Filter::new(LevelFilter::Info))?,
        is_console_enabled: true,
        file: None,
    })?;
    let mut args = std::env::args().skip(1);
    let count = args
        .next()
        .map_or(Ok(DEFAULT_CREATURES), |arg| arg.parse())?;
    let max_frame_rate = args.next().map(|arg| arg.parse()).transpose()?;

    let jobs = JobSystem::new()?;
    let mut app = App::new(AppSettings::new(SEED));
    app.add_rng_stream::<WanderRng>();
    populate(&mut app, count)?;
    app.world_mut()
        .insert_resource(Camera::for_project(&art::project()?));
    app.world_mut().insert_resource(ClearColor(BACKGROUND));
    app.world_mut().insert_resource(arena_border());
    app.world_mut().insert_resource(DemoClock::default());

    let (schedule, world) = app.simulation_mut();
    let stage = schedule.add_stage("demo.simulation");
    schedule.add_system(world, stage, "demo.wander", wander);
    schedule.add_system(world, stage, "demo.move", move_creatures);
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage("demo.presentation");
    schedule.add_system(world, stage, "demo.drift_camera", drift_camera);
    schedule.add_system(world, stage, "demo.report", report);

    info!("{count} creatures, {}", pacing(max_frame_rate));
    let settings = WindowSettings {
        pacing: pacing(max_frame_rate),
        ..WindowSettings::new("Fresnel sprite demo")
    };
    fresnel_platform::run(&mut app, &jobs, settings)?;
    Ok(())
}
