//! Mini golf hole demo, M6's playable prototype: one hole in the dark, assembled from the test kit's pieces, played
//! from the tee to the cup with the mouse or a gamepad (docs/decisions/0055-first-game-mini-golf-in-the-dark.md).
//!
//! The hole is a scene, `examples/minigolf_hole/content/scenes/course.scene.ron`, of the kit's pieces and their
//! collision, as in the kit demo (`examples/minigolf_kit`), whose ball, aim and sounds it shares, on a grid of 1 m
//! tiles, each turned by quarter turns (`Turn`). From the tee, the lane runs north past a lantern, over a hump, turns
//! east past a second lantern and over a kicker, turns north then west, past a third lantern, to the cup. The scripts
//! find the tee, the cup, the torches and the flag by their tags. The file is in the engine's form, as the editor saves
//! it (`cargo run -p fresnel_editor --example minigolf_hole --release`): it holds no comments. No sun lights it: the
//! glowing ball does, its light casting the rails' and the lanterns' shadows as it rolls; three lanterns, whose torches
//! the ball lights when it passes near them, their light staying on; and a faint light over the cup's flag.
//!
//! | Mouse and keyboard | Gamepad | Does |
//! |---|---|---|
//! | Press near the ball, pull back, release | Left stick, then hold A / ✕ and release | Aims, then shoots |
//! | Right click, Escape | B / ○ | Cancels the shot |
//! | W, A, S, D (Z, Q, S, D on AZERTY), arrows, middle button drag | Right stick | Looks around the hole while the ball rests |
//! | Space | Right stick press | Brings the view back to the ball |
//! | Enter | Start | Starts the hole again |
//!
//! **Rules** (`content/scripts/rules.luau`, simulation): each shot is a stroke, against a par; a ball leaving the
//! course comes back where it was shot from, a stroke added; the ball coming to rest in the cup ends the hole: it
//! stays there, out of play, and the round's result shows. **Torches** (`torches.luau`, simulation): the ball lights
//! a torch through its zone, all of them light up once it is in the cup, and they go out for a new round. **Lights**
//! (`lights.luau`, presentation): the ball's light and glow, the torches fading in and flickering, their lanterns'
//! glow, the flag's light. The score is the `Scorecard` component the rules write, drawn by the demo with the
//! engine's screen text (`scorecard.rs`) until the game UI exists. The **camera** follows the ball, gliding after it
//! (`camera.rs`).
//!
//! **Edited while it runs**, with the `dev` feature: the scripts (the par, the penalty, the lights' brightness...),
//! the hole's scene (move a piece, a lantern, the cup), the ball's and the surfaces' tuning and the mixer, which are
//! the kit demo's (`examples/minigolf_kit/content/physics`, `audio/mixer.ron`), and the sounds' script
//! (`examples/minigolf_kit/content/scripts/sounds.luau`). The sounds play quietly, but mind the volume in headphones.
//!
//! The pieces are not in the repository: build, render and pack them first, as the kit demo explains
//! (`examples/minigolf_kit/main.rs`). Then run
//! `cargo run -p fresnel_platform --example minigolf_hole --release --features dev [-- <content directory>]`: the
//! packed pieces are read from `target/minigolf_kit/content` unless another directory is given.

#[path = "../minigolf_kit/aim.rs"]
mod aim;
#[path = "../minigolf_kit/aim_path.rs"]
mod aim_path;
#[path = "../minigolf_kit/aim_view.rs"]
mod aim_view;
#[path = "../minigolf_kit/ball.rs"]
mod ball;
mod camera;
#[path = "../test_content/content.rs"]
mod content;
mod look;
#[path = "../minigolf_kit/music.rs"]
mod music;
mod scorecard;
#[path = "../minigolf_kit/sounds.rs"]
mod sounds;
#[path = "../audio/synth.rs"]
mod synth;
#[path = "../minigolf_kit/type_definitions.rs"]
mod type_definitions;

use std::error::Error;

use fresnel_app::{App, AppSettings};
use fresnel_assets::{Assets, ProjectSettings, Scene, SceneSpawner, VirtualPath};
use fresnel_core::info;
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_input::{Bindings, ButtonAction, ButtonInput, GamepadButton, KeyCode};
use fresnel_jobs::JobSystem;
use fresnel_platform::WindowSettings;
use fresnel_render::{Camera, ScreenText, Texture};

use crate::aim::Aim;
use crate::ball::{Shot, TEE};
use crate::camera::HoleCamera;

/// The demo's name: its outputs go to `target/minigolf_hole`.
const DEMO: &str = "minigolf_hole";
/// Seed of the app: the torches' flicker draws from it.
const SEED: u64 = 0;

/// The content directory when the command line does not give one, where the kit's pieces are packed.
const DEFAULT_CONTENT_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/minigolf_kit/content"
);
/// The kit demo's content, in the repository: the ball's and the surfaces' tuning, the mixer, the sounds' script.
const KIT_CONTENT_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/minigolf_kit/content");
/// The demo's own content, in the repository: the hole and its scripts.
const DEMO_CONTENT_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/examples/minigolf_hole/content"
);
const HOLE: &str = "scenes/course.scene.ron";
const BALL_SETTINGS: &str = "physics/ball.ron";
const SURFACES: &str = "physics/surfaces.ron";
const RULES: &str = "scripts/rules.luau";
const TORCHES: &str = "scripts/torches.luau";
const LIGHTS: &str = "scripts/lights.luau";
const SOUNDS: &str = "scripts/sounds.luau";

/// Starts the hole again: read by the rules, by its name.
const RESTART: ButtonAction = ButtonAction::new("hole.restart");

/// The height of the view, in meters: a few tiles around the ball.
const VIEW_HEIGHT_M: f32 = 5.0;

fn main() -> Result<(), Box<dyn Error>> {
    fresnel_core::log::init(LogConfig {
        filter: Filter::from_env_or(Filter::new(LevelFilter::Info))?,
        is_console_enabled: true,
        file: None,
    })?;
    let settings = ProjectSettings::load(content::PROJECT_FILE)?;
    let mut content = content::mount(DEFAULT_CONTENT_DIR, "examples/minigolf_kit/main.rs")?;
    sounds::mount(&mut content)?;
    content.mount_directory("minigolf_kit", KIT_CONTENT_DIR)?;
    content.mount_directory("minigolf_hole", DEMO_CONTENT_DIR)?;
    let mut scenes = Assets::<Scene>::new();
    let mut spawner = SceneSpawner::new();
    spawner.spawn(scenes.load(&content, &VirtualPath::new(HOLE)?));

    let jobs = JobSystem::new()?;
    let mut app = App::new(AppSettings::new(SEED));
    app.add_input_stream::<Shot>();
    let mut bindings = Bindings::new();
    aim::bind(&mut bindings);
    camera::bind(&mut bindings);
    bindings.bind_button(RESTART, ButtonInput::Key(KeyCode::Enter));
    bindings.bind_button(RESTART, ButtonInput::Gamepad(GamepadButton::Start));
    fresnel_input::add_actions(&mut app, bindings);
    let world = app.world_mut();
    world.insert_resource(content);
    world.insert_resource(scenes);
    world.insert_resource(spawner);
    world.insert_resource(Camera {
        target: TEE,
        view_height: VIEW_HEIGHT_M,
        ..Camera::for_project(&settings)
    });
    world.insert_resource(settings);
    look::insert(world);
    world.insert_resource(HoleCamera::default());
    world.insert_resource(ScreenText::new());
    world.insert_resource(Aim::default());
    let mut textures = Assets::<Texture>::new();
    let disc = textures.add(ball::disc()?);
    world.insert_resource(textures);
    ball::spawn(world, disc);
    aim_view::spawn(world, disc);
    scorecard::spawn(world);
    // The ball, the static world it rolls on and the physics' scene components, before the scene spawns and before
    // the rules, which see the ball moved in their tick.
    fresnel_physics::add_balls(
        &mut app,
        &VirtualPath::new(BALL_SETTINGS)?,
        &VirtualPath::new(SURFACES)?,
    );
    fresnel_script::add_script(&mut app, &VirtualPath::new(RULES)?)?;
    fresnel_script::add_script(&mut app, &VirtualPath::new(TORCHES)?)?;
    fresnel_script::add_presentation_script(&mut app, &VirtualPath::new(LIGHTS)?)?;
    fresnel_script::add_presentation_script(&mut app, &VirtualPath::new(SOUNDS)?)?;
    let (schedule, world) = app.input_mut();
    let stage = schedule.add_stage("demo.input");
    schedule.add_system(world, stage, "demo.send_shots", aim::send_shots);
    let (schedule, world) = app.simulation_mut();
    let stage = schedule.add_stage("demo.ball");
    schedule.add_system(world, stage, "demo.shoot", ball::shoot);
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage("demo.presentation");
    // In this order: the camera moves before the aim is drawn through it, and before the listener stands there.
    schedule.add_system(world, stage, "demo.camera", camera::follow);
    schedule.add_system(world, stage, "demo.aim_view", aim_view::draw);
    schedule.add_system(world, stage, "demo.ball_size", ball::size_sprites);
    schedule.add_system(world, stage, "demo.scorecard", scorecard::draw);
    schedule.add_system(world, stage, "demo.listener", sounds::follow_camera);
    // After the systems and the scripts that play sounds and place the listener: heard in the same frame.
    sounds::add(&mut app)?;

    type_definitions::write(&mut app, DEMO)?;

    info!("a mini golf hole in the dark: from the tee to the cup");
    fresnel_platform::run(
        &mut app,
        &jobs,
        WindowSettings::new("Fresnel mini golf hole demo"),
    )?;
    Ok(())
}
