//! Animated sprite demo: the test model, rendered in Blender and packed into atlases, walking under the player's
//! control, among eight copies of itself standing in a ring, each facing one of the rendered directions.
//!
//! The model walks while a direction is held, as the screen shows it, and stands idle otherwise; it faces where it
//! walks, and must look so in every direction. The copies of the ring play `idle`, each seen from another
//! direction: going round the ring, they turn one step at a time.
//!
//! The model is not in the repository: render and pack it first, from the workspace's root, with Blender 4.5
//! (docs/asset-pipeline.md):
//!
//! ```text
//! cargo run -p fresnel_tools -- test-model target/test_model.blend
//! cargo run -p fresnel_tools -- render target/test_model.blend --output target/test_model --project crates/fresnel_platform/examples/animated_sprite/project.ron
//! cargo run -p fresnel_tools -- pack target/test_model --output target/animated_sprite/content/sprites/test_model
//! ```
//!
//! Then run `cargo run -p fresnel_platform --example animated_sprite --features dev [-- <content directory>]`:
//! the content is read from `target/animated_sprite/content` unless another directory is given.
//!
//! | Keyboard | Gamepad (with `dev`) | Does |
//! |---|---|---|
//! | W, A, S, D (Z, Q, S, D on a French keyboard), or the arrows | Left stick, directional pad | Walks |
//!
//! **Hot reload**, with the `dev` feature: change the model in Blender (or `crates/fresnel_tools/blender/test_model.py`
//! and build it again), render and pack it again while the demo runs: every copy changes on screen, without a
//! restart.

use std::error::Error;
use std::f32::consts::TAU;
use std::path::PathBuf;

use fresnel_app::{App, AppSettings, InputCommands, Position, SimulationTime};
use fresnel_assets::{Assets, PackedSprite, ProjectSettings, VirtualFileSystem, VirtualPath};
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_core::math::{Vec2, Vec3};
use fresnel_core::{error, info};
use fresnel_ecs::{Component, Query, Res, ResMut, With};
use fresnel_input::{
    Actions, AxisAction, Bindings, ButtonAxis, ButtonInput, GamepadButton, GamepadStick, KeyCode,
};
use fresnel_jobs::JobSystem;
use fresnel_platform::WindowSettings;
use fresnel_render::{AnimatedSprite, Camera, ClearColor, Color, DebugLines};

/// Seed of the app; nothing in the demo is random.
const SEED: u64 = 0;

/// The demo's project settings, which the model must be rendered with.
const PROJECT_FILE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/examples/animated_sprite/project.ron"
);
/// The content directory when the command line does not give one, where the model is packed.
const DEFAULT_CONTENT_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/animated_sprite/content"
);
/// The test model's description, in the content.
const MODEL: &str = "sprites/test_model/sprite.ron";
/// The test model's animations.
const IDLE: &str = "idle";
const WALK: &str = "walk";

const MOVE: AxisAction = AxisAction::new("demo.move");

/// Walking speed of the model, in meters per second: a person's.
const WALK_SPEED_M_PER_S: f32 = 1.4;
/// Meters from the origin to the edges of the ground, which the model stays on.
const GROUND_HALF_SIZE_M: f32 = 6.0;
/// Distance of the ring of copies from the origin, in meters.
const RING_RADIUS_M: f32 = 3.5;
/// Copies in the ring: one per direction the model is rendered from (the project's `sprite_directions`).
const RING_COPIES: u32 = 8;
/// The zoom: meters of the world the window's height shows. Close enough to see the model's details.
const VIEW_HEIGHT_M: f32 = 9.0;

/// Background: a dark blue grey, linear.
const BACKGROUND: Color = Color::new(0.02, 0.025, 0.035);
/// The ground's grid lines, one per meter.
const GRID: Color = Color::new(0.05, 0.055, 0.07);

/// What the player asks the simulation for.
enum PlayerCommand {
    /// Walk this tick, in this direction of the ground, of length 1 at most.
    Walk(Vec2),
}

/// The model the player walks.
struct Walker;
impl Component for Walker {}

/// How far the walker went during the last tick, along the ground, in meters: zero while it stands.
#[derive(Default)]
struct Stride(Vec2);
impl Component for Stride {}

/// The demo's bindings: W A S D (Z Q S D in French) and the arrows, the left stick and the directional pad.
fn bindings() -> Bindings {
    let key = ButtonInput::Key;
    let gamepad = ButtonInput::Gamepad;
    let mut bindings = Bindings::new();
    for (up, down, left, right) in [
        (KeyCode::KeyW, KeyCode::KeyS, KeyCode::KeyA, KeyCode::KeyD),
        (
            KeyCode::ArrowUp,
            KeyCode::ArrowDown,
            KeyCode::ArrowLeft,
            KeyCode::ArrowRight,
        ),
    ] {
        bindings.bind_axis(
            MOVE,
            ButtonAxis {
                up: key(up),
                down: key(down),
                left: key(left),
                right: key(right),
            },
        );
    }
    bindings.bind_axis(MOVE, GamepadStick::Left);
    bindings.bind_axis(
        MOVE,
        ButtonAxis {
            up: gamepad(GamepadButton::DPadUp),
            down: gamepad(GamepadButton::DPadDown),
            left: gamepad(GamepadButton::DPadLeft),
            right: gamepad(GamepadButton::DPadRight),
        },
    );
    bindings
}

/// Input schedule: turns the direction held into the walk of the tick about to run, as the screen shows it.
fn send_commands(
    actions: Res<Actions>,
    camera: Res<Camera>,
    mut player: ResMut<InputCommands<PlayerCommand>>,
) {
    let direction = actions.axis(MOVE);
    if direction != Vec2::ZERO {
        player.send(PlayerCommand::Walk(
            camera.angle.ground_direction(direction),
        ));
    }
}

/// Simulation: walks the walker as the commands say, within the ground, and records its stride.
fn walk(
    time: Res<SimulationTime>,
    player: Res<InputCommands<PlayerCommand>>,
    mut walkers: Query<(&mut Position, &mut Stride), With<Walker>>,
) {
    let step_m = WALK_SPEED_M_PER_S * time.step_secs();
    let stride: Vec2 = player
        .current()
        .map(|PlayerCommand::Walk(direction)| *direction * step_m)
        .sum();
    for (position, last_stride) in walkers.iter_mut() {
        let bounds = Vec2::splat(GROUND_HALF_SIZE_M);
        let walked = (position.current.truncate() + stride).clamp(-bounds, bounds);
        last_stride.0 = walked - position.current.truncate();
        position.current = walked.extend(0.0);
    }
}

/// Presentation: the walker walks while it moves, facing where it goes, and stands idle otherwise.
fn show_walker(mut walkers: Query<(&Stride, &mut AnimatedSprite)>) {
    for (stride, sprite) in walkers.iter_mut() {
        if stride.0 == Vec2::ZERO {
            sprite.play(IDLE);
        } else {
            sprite.play(WALK);
            sprite.face(stride.0);
        }
    }
}

/// The ground's grid, drawn once: debug lines stay until cleared.
fn grid() -> DebugLines {
    let mut lines = DebugLines::new();
    let half = GROUND_HALF_SIZE_M as i32;
    for step in -half..=half {
        let along = step as f32;
        let edge = GROUND_HALF_SIZE_M;
        lines.push(
            Vec3::new(along, -edge, 0.0),
            Vec3::new(along, edge, 0.0),
            GRID,
        );
        lines.push(
            Vec3::new(-edge, along, 0.0),
            Vec3::new(edge, along, 0.0),
            GRID,
        );
    }
    lines
}

/// The content: the directory the command line gives, or the default one, where the model is packed.
fn content() -> Result<VirtualFileSystem, Box<dyn Error>> {
    let directory = std::env::args()
        .nth(1)
        .map_or_else(|| PathBuf::from(DEFAULT_CONTENT_DIR), PathBuf::from);
    let mut content = VirtualFileSystem::new();
    if let Err(problem) = content.mount_directory("demo", &directory) {
        error!(
            "{problem}: render and pack the test model first, as `examples/animated_sprite/main.rs` explains"
        );
        return Err(problem.into());
    }
    Ok(content)
}

/// Spawns the walker at the origin and the ring of copies around it, each facing one direction, outwards.
fn populate(app: &mut App, model: fresnel_assets::Handle<PackedSprite>) {
    let world = app.world_mut();
    world.spawn((
        Walker,
        Stride::default(),
        Position::new(Vec3::ZERO),
        AnimatedSprite::new(model, IDLE),
    ));
    for copy in 0..RING_COPIES {
        let heading = copy as f32 * TAU / RING_COPIES as f32;
        let outwards = Vec2::new(heading.sin(), heading.cos());
        let mut sprite = AnimatedSprite::new(model, IDLE);
        sprite.face(outwards);
        world.spawn((
            Position::new((outwards * RING_RADIUS_M).extend(0.0)),
            sprite,
        ));
    }
}

fn add_systems(app: &mut App) {
    let (schedule, world) = app.input_mut();
    let stage = schedule.add_stage("demo.input");
    schedule.add_system(world, stage, "demo.send_commands", send_commands);

    let (schedule, world) = app.simulation_mut();
    let stage = schedule.add_stage("demo.simulation");
    schedule.add_system(world, stage, "demo.walk", walk);

    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage("demo.presentation");
    schedule.add_system(world, stage, "demo.show_walker", show_walker);
}

fn main() -> Result<(), Box<dyn Error>> {
    fresnel_core::log::init(LogConfig {
        filter: Filter::from_env_or(Filter::new(LevelFilter::Info))?,
        is_console_enabled: true,
        file: None,
    })?;
    let settings = ProjectSettings::load(PROJECT_FILE)?;
    let content = content()?;
    let mut sprites = Assets::<PackedSprite>::new();
    let model = sprites.load(&content, &VirtualPath::new(MODEL)?);

    let jobs = JobSystem::new()?;
    let mut app = App::new(AppSettings::new(SEED));
    app.add_input_stream::<PlayerCommand>();
    fresnel_input::add_actions(&mut app, bindings());
    let world = app.world_mut();
    world.insert_resource(content);
    world.insert_resource(sprites);
    world.insert_resource(settings);
    world.insert_resource(Camera {
        view_height: VIEW_HEIGHT_M,
        ..Camera::for_project(&settings)
    });
    world.insert_resource(ClearColor(BACKGROUND));
    world.insert_resource(grid());
    populate(&mut app, model);
    add_systems(&mut app);

    info!("W A S D (Z Q S D), the arrows or the left stick walk the model");
    fresnel_platform::run(
        &mut app,
        &jobs,
        WindowSettings::new("Fresnel animated sprite demo"),
    )?;
    Ok(())
}
