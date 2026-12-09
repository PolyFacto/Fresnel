//! Sprite stress demo: the reference measurement of the engine in a window. The horde of the simulation's
//! stress scene (`fresnel_app/examples/stress_scene/horde.rs`) runs at 60 ticks per second and every enemy is
//! drawn as a sprite: thousands of moving sprites, the profiling overlay on F3.
//!
//! Run with `cargo run -p fresnel_platform --example sprite_stress --features profiling --release [-- <enemies>]
//! [--measure]`: 10,000 enemies by default; `--measure` starts the measurement series at once.
//!
//! | Key | Does |
//! |---|---|
//! | 1 to 5 | Replaces the horde with 1,000, 10,000, 50,000, 100,000 or 200,000 enemies (a short hitch) |
//! | M | Measures 10,000, 50,000 then 100,000 enemies, and logs the figures (about 45 s); during a series, logs where it stands |
//! | V | Switches VSync: off at startup, to measure how fast frames can go |
//! | C | Switches the camera: the whole arena (where measurements are made), or close behind the hero |
//! | F3 | Shows the profiling overlay |
//!
//! The hero (the big green creature) circles the arena, a stone pillar stands at each corner; the enemies chase it when close, keep away from each
//! other, and die in its aura (the yellow circle), to come back elsewhere. Close behind the hero, the motion
//! must look smooth at any frame rate. The figures recorded as baselines are in `docs/performance.md`.

#[path = "../sprites/art.rs"]
mod art;
mod controls;
#[path = "../../../fresnel_app/examples/stress_scene/horde.rs"]
mod horde;
mod measure;
mod scene;

use std::error::Error;

use fresnel_assets::Assets;
use fresnel_core::info;
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_jobs::JobSystem;
use fresnel_platform::{FramePacing, WindowSettings};
use fresnel_render::{Camera, ClearColor, DebugLines, Texture};

use controls::HordeOrder;
use measure::Series;
use scene::View;

/// Seed of the horde: the same at every run, so that runs compare.
const SEED: u64 = 0x5EED;
/// Enemies when the command line does not say.
const DEFAULT_ENEMIES: u32 = 10_000;
/// The command line's flag starting the measurement series at once.
const MEASURE_FLAG: &str = "--measure";
/// VSync off and no frame rate limit: frames go as fast as the machine can make them.
const UNPACED: FramePacing = FramePacing {
    is_vsync_enabled: false,
    max_frame_rate: None,
};

fn main() -> Result<(), Box<dyn Error>> {
    fresnel_core::log::init(LogConfig {
        filter: Filter::from_env_or(Filter::new(LevelFilter::Info))?,
        is_console_enabled: true,
        file: None,
    })?;
    let (flags, counts): (Vec<String>, Vec<String>) = std::env::args()
        .skip(1)
        .partition(|arg| arg == MEASURE_FLAG);
    let enemy_count = counts
        .first()
        .map_or(Ok(DEFAULT_ENEMIES), |arg| arg.parse())?;

    let jobs = JobSystem::new()?;
    let mut app = horde::app(SEED, enemy_count);
    // The first tick spawns the horde and its arena, which the presentation reads from the first frame on.
    app.run_ticks(1, &jobs)?;
    let mut textures = Assets::<Texture>::new();
    let content = art::content()?;
    let art = scene::Art::load(&mut textures, &content)?;
    let world = app.world_mut();
    world.insert_resource(textures);
    world.insert_resource(content);
    world.insert_resource(ClearColor(scene::BACKGROUND));
    world.insert_resource(Camera::for_project(&art::project()?));
    world.insert_resource(DebugLines::new());
    world.insert_resource(View::default());
    world.insert_resource(HordeOrder::default());
    let mut series = Series::default();
    if !flags.is_empty() {
        series.start();
    }
    world.insert_resource(series);
    scene::spawn_props(world, &art);
    world.insert_resource(art);
    fresnel_input::add_actions(&mut app, controls::bindings());

    let (schedule, world) = app.input_mut();
    let stage = schedule.add_stage("demo.input");
    schedule.add_system(world, stage, "demo.send_order", controls::send_order);
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage("demo.presentation");
    schedule.add_system(world, stage, "demo.controls", controls::control);
    schedule.add_system(world, stage, "demo.measure", measure::measure);
    schedule.add_system(world, stage, "demo.dress_enemies", scene::dress_enemies);
    schedule.add_system(world, stage, "demo.follow_hero", scene::follow_hero);
    schedule.add_system(world, stage, "demo.place_pillars", scene::place_pillars);
    schedule.add_system(world, stage, "demo.frame_camera", scene::frame_camera);
    schedule.add_system(world, stage, "demo.draw_lines", scene::draw_lines);

    info!("{enemy_count} enemies, {UNPACED}");
    let settings = WindowSettings {
        pacing: UNPACED,
        ..WindowSettings::new("Fresnel sprite stress demo")
    };
    fresnel_platform::run(&mut app, &jobs, settings)?;
    Ok(())
}
