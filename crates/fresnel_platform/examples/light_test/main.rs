//! Light test demo (issue #180): the test scene's models on a floor, before a plain wall, lit by every light the
//! engine has, to compare, light by light, with Blender's render of the same scene with the same lights
//! (docs/architecture/rendering.md#light-test).
//!
//! The scene is `examples/light_test/content/scenes/light_test.scene.ron`: an ambient light, three directional lights
//! (a low sun, the noon sun, the moon; one at a time is on), three point lights (near the wall, far from it, and one of
//! short range near the floor), a spot light high on the left aimed past the test model at the ball, a ceiling panel
//! (an area light) above the camera's side, tilted towards the polished ball, the plaster wall, the stone pillar, the
//! polished ball on its pedestal, a barrel, a glowing brazier, and the test model standing still on a slab of polished
//! stone, a puddle before the pillars (issue #193); two fog volumes, off at first: a mist on the floor around the
//! barrel and the pillar, and a haze everywhere (issue #197); two places with their own ambient light, off at first:
//! a crypt on the left, dark and cold, and a courtyard on the right, under a bright sky, the polished ball between
//! them (issue #194). The editor opens it too.
//!
//! **Keys.** Space goes to the next shot: each light alone, the emission alone, every light under each directional
//! light, then each fog volume under the ambient light; the exposure follows a light meter held at the camera's
//! target. 1 switches the ambient light, 2 the directional light, 3 the emission, 4 to 9 the point lights, then the
//! spot lights, then the area lights, 0 the fog volumes, L the places, R the screen-space reflections (off but in
//! their own shots, which Blender renders with one glossy bounce, and in the places', the last ones, each rendered by
//! Blender under that place's ambient light); S goes to the next directional light. The up and down arrows brighten or darken the picture by half an exposure value; P goes to the
//! next quality preset, T to the other tonemapper; B turns the bloom on (off at first, Blender having none). With the
//! `dev` feature, F4 shows the debug views (the light alone, the shadows, ...). The text in the corner says what is
//! on.
//!
//! **Captures**, for Blender: C saves what the window shows, and a description of it, into
//! `target/light_test/<what is on>/`; `--capture-all` saves every shot, numbered, then quits. Then
//! `cargo run -p fresnel_tools --release -- light-reference target/light_test --models target/test_scene` renders
//! each capture in Blender and writes, beside it, Blender's picture and the comparison of both.
//!
//! **Steadiness.** `--capture-run=<view>` shows the view `--capture-all` numbers so, lets the frames settle, saves 32
//! frames 7 frames apart into `target/light_test/run/`, then quits; `--pan-px=<pixels>` pans the camera to the right
//! all along, by that many pixels between two captures (with a fraction, a drift: the captures see the picture
//! between two pixels too). `--preset=<low|medium|high|ultra>`,
//! `--anti-aliasing=<off|fxaa|smaa|taa>` and `--no-shadows` change the quality the demo starts at. Then
//! `cargo run -p fresnel_tools --release -- steadiness target/light_test/run [--pan-px <pixels>]` counts the pixels
//! that vary over the run, in a rectangle of the picture alone with `--region`
//! (docs/architecture/rendering.md#steadiness).
//!
//! The models are not in the repository: build, render and pack them first, from the workspace's root, with
//! Blender 4.5, as `examples/test_scene/main.rs` explains, the wall too (`wall`), and the test model's Blender file
//! into the same directory as the props':
//!
//! ```text
//! cargo run -p fresnel_tools -- test-scene target/test_scene
//! cargo run -p fresnel_tools -- render target/test_scene/wall.blend --output target/test_scene/wall --project crates/fresnel_platform/examples/test_content/project.ron
//! cargo run -p fresnel_tools -- pack target/test_scene/wall --output target/test_scene/content/sprites/wall --project crates/fresnel_platform/examples/test_content/project.ron
//! cargo run -p fresnel_tools -- test-model target/test_scene/test_model.blend
//! ```
//!
//! (and `render` then `pack` of the ground, pillar, brazier, ball, barrel, puddle and test model, as for the test
//! scene, and of the slab, `slab`, as of the wall).
//! Then run `cargo run -p fresnel_platform --example light_test --release --features dev,profiling
//! [-- <content directory>]`: the packed models are read from `target/test_scene/content` unless another directory
//! is given.

mod capture;
#[path = "../test_content/content.rs"]
mod content;
mod frame_run;
mod legend;
mod switchboard;

use std::error::Error;
use std::path::PathBuf;

use fresnel_app::{App, AppSettings};
use fresnel_assets::{Assets, PackedSprite, ProjectSettings, Scene, SceneSpawner, VirtualPath};
use fresnel_core::info;
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_core::math::Vec3;
use fresnel_ecs::Query;
use fresnel_input::Bindings;
use fresnel_jobs::JobSystem;
use fresnel_platform::WindowSettings;
use fresnel_render::{
    AnimatedSprite, AntiAliasing, Bloom, Camera, ClearColor, Color, Exposure, PostProcess,
    QualityPreset, RenderQuality, ScreenText, Tonemapping,
};
use fresnel_volumes::{Volume, VolumeShape};

use crate::capture::{CAPTURE_ALL_OPTION, CaptureHost, Captures};
use crate::frame_run::{CAPTURE_RUN_OPTION, FrameRun, PAN_OPTION};
use crate::switchboard::{MeteredLook, Switchboard};

/// Seed of the app; nothing in the demo is random.
const SEED: u64 = 0;
/// The packed models, when the command line names no content directory.
const DEFAULT_CONTENT_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/test_scene/content"
);
/// The demo's own content, over the packed models: its scene.
const DEMO_CONTENT_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/light_test/content");
/// The scene, in the content.
const SCENE: &str = "scenes/light_test.scene.ron";
/// Where the captures are written.
const CAPTURE_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/light_test");

/// What the camera looks at: the floor before the wall, a meter from it, 0.8 m up: the whole wall in view. The arrows
/// pan the camera from there across the scene's grading volumes; the exposure meter stays there.
pub const CAMERA_TARGET: Vec3 = Vec3::new(0.7, 0.7, 0.8);
/// Meters of the world the window's height shows: at the default window's 720 pixels, the 128 pixels a meter the
/// models were rendered at, drawn as they are.
const VIEW_HEIGHT_M: f32 = 5.625;
/// Where nothing is drawn: black. The floor reaches past the window's edges.
const BACKGROUND: Color = Color::new(0.0, 0.0, 0.0);

/// The command line's options changing the quality the demo starts at: the preset and the anti-aliasing, each
/// followed by `=` and its name, and the shadows off.
const PRESET_OPTION: &str = "--preset";
const ANTI_ALIASING_OPTION: &str = "--anti-aliasing";
const NO_SHADOWS_OPTION: &str = "--no-shadows";

/// The value of the command line's option `name`, given as `name=value`: a value of its own would be taken for the
/// content directory (`content::mount`).
fn option_value(name: &str) -> Option<String> {
    std::env::args().find_map(|argument| {
        let value = argument.strip_prefix(name)?.strip_prefix('=')?;
        Some(value.to_owned())
    })
}

/// The quality the demo starts at: the default preset's or the one the command line names, but what it says of the
/// anti-aliasing and the shadows.
fn quality() -> Result<RenderQuality, Box<dyn Error>> {
    let mut quality = match option_value(PRESET_OPTION) {
        Some(name) => QualityPreset::ALL
            .into_iter()
            .find(|preset| preset.to_string().eq_ignore_ascii_case(&name))
            .ok_or_else(|| format!("{PRESET_OPTION}={name}: low, medium, high or ultra"))?
            .quality(),
        None => RenderQuality::default(),
    };
    if let Some(name) = option_value(ANTI_ALIASING_OPTION) {
        quality.anti_aliasing = match name.as_str() {
            "off" => AntiAliasing::Off,
            "fxaa" => AntiAliasing::Fxaa,
            "smaa" => AntiAliasing::Smaa,
            "taa" => AntiAliasing::Taa,
            _ => {
                return Err(
                    format!("{ANTI_ALIASING_OPTION}={name}: off, fxaa, smaa or taa").into(),
                );
            }
        };
    }
    if std::env::args().any(|argument| argument == NO_SHADOWS_OPTION) {
        quality.shadows = None;
    }
    Ok(quality)
}

/// What the command line asks to capture: a run of frames, every shot, or what C says.
fn captures() -> Result<Captures, Box<dyn Error>> {
    let pan_px = option_value(PAN_OPTION).map_or(Ok(0.0), |pixels| pixels.parse())?;
    Ok(match option_value(CAPTURE_RUN_OPTION) {
        Some(view) => Captures::run(FrameRun::new(view.parse()?, pan_px)),
        None if std::env::args().any(|argument| argument == CAPTURE_ALL_OPTION) => Captures::all(),
        None => Captures::default(),
    })
}

/// Holds every animated sprite on its animation's first frame: Blender renders that frame (presentation).
fn hold_still(mut sprites: Query<&mut AnimatedSprite>) {
    for sprite in sprites.iter_mut() {
        sprite.time_secs = 0.0;
    }
}

fn add_systems(app: &mut App) {
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage("demo.presentation");
    schedule.add_system(world, stage, "demo.take_stock", switchboard::take_stock);
    schedule.add_system(world, stage, "demo.request_capture", capture::request);
    schedule.add_system(world, stage, "demo.control", switchboard::control);
    schedule.add_system(world, stage, "demo.apply", switchboard::apply);
    schedule.add_system(world, stage, "demo.hold_still", hold_still);
    schedule.add_system(world, stage, "demo.describe", capture::describe);
    schedule.add_system(world, stage, "demo.legend", legend::write);
}

fn main() -> Result<(), Box<dyn Error>> {
    fresnel_core::log::init(LogConfig {
        filter: Filter::from_env_or(Filter::new(LevelFilter::Info))?,
        is_console_enabled: true,
        file: None,
    })?;
    let settings = ProjectSettings::load(content::PROJECT_FILE)?;
    let mut content = content::mount(DEFAULT_CONTENT_DIR, "examples/light_test/main.rs")?;
    content.mount_directory("light_test", DEMO_CONTENT_DIR)?;
    let camera = Camera {
        target: CAMERA_TARGET,
        view_height: VIEW_HEIGHT_M,
        ..Camera::for_project(&settings)
    };
    let mut scenes = Assets::<Scene>::new();
    let mut spawner = SceneSpawner::new();
    spawner.spawn(scenes.load(&content, &VirtualPath::new(SCENE)?));
    let quality = quality()?;
    let captures = captures()?;

    let jobs = JobSystem::new()?;
    let mut app = App::new(AppSettings::new(SEED));
    let mut bindings = Bindings::new();
    // A run of frames measures a still scene: no key changes the shot, the lights or the camera under it.
    if captures.run.is_none() {
        switchboard::bind(&mut bindings);
        capture::bind(&mut bindings);
    }
    fresnel_input::add_actions(&mut app, bindings);
    add_systems(&mut app);
    let world = app.world_mut();
    world.insert_resource(content);
    world.insert_resource(scenes);
    world.insert_resource(spawner);
    world.insert_resource(Assets::<PackedSprite>::new());
    world.insert_resource(settings);
    world.insert_resource(camera);
    world.insert_resource(ClearColor(BACKGROUND));
    // The look everywhere, below the scene's grading volumes: the metered exposure, the bloom off at first, for the
    // comparison with Blender, which has none.
    world.spawn((
        MeteredLook,
        Volume::new(VolumeShape::Everywhere),
        PostProcess {
            bloom_intensity: Some(0.0),
            ..PostProcess::with_exposure(Exposure::DEFAULT.ev100)
        },
    ));
    world.insert_resource(Tonemapping::default());
    world.insert_resource(quality);
    world.insert_resource(Bloom::default());
    world.insert_resource(ScreenText::new());
    world.insert_resource(Switchboard::new(quality));
    world.insert_resource(captures);

    info!("the light test: Space for the next shot, C to capture it for Blender");
    fresnel_platform::run_hosted(
        &mut app,
        &jobs,
        WindowSettings::new("Fresnel light test demo"),
        &mut CaptureHost::new(PathBuf::from(CAPTURE_DIR)),
    )?;
    Ok(())
}
