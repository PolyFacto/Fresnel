//! The hole as a game: its content and its app, made the same way by the demo's binary, which spawns the hole in
//! it, and by the engine's editor, which plays the scene it edits in it (`fresnel_editor`'s `minigolf_hole`
//! example, ADR 0068). A game splits its setup the same way, so that its editor plays it as it runs.

use std::error::Error;

use fresnel_app::{App, AppSettings};
use fresnel_assets::{ProjectSettings, VirtualFileSystem, VirtualPath};
use fresnel_core::error;
use fresnel_input::{Bindings, ButtonAction, ButtonInput, GamepadButton, KeyCode};
use fresnel_render::{Camera, ScreenText, Texture};

use crate::aim::Aim;
use crate::ball::{Shot, TEE};
use crate::camera::HoleCamera;
use crate::{aim, aim_view, ball, camera, content, look, scorecard, sounds};

/// The hole's scene: the crypt, M8's demo. M6's hole in the dark is `scenes/course.scene.ron`.
pub const HOLE: &str = "scenes/crypt.scene.ron";
/// Seed of the app: the torches' flicker draws from it.
const SEED: u64 = 0;

/// The content directory when the command line does not give one, where the kit's pieces are packed. Reached
/// through the crates' directory, so that the engine's editor finds it too, as the two directories below.
const DEFAULT_CONTENT_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/minigolf_kit/content"
);
/// Where the test scene's props are packed: the crypt's floor, walls, pillars, braziers, barrels and marks.
const TEST_SCENE_CONTENT_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/test_scene/content"
);
/// The kit demo's content, in the repository: the ball's and the surfaces' tuning, the mixer, the sounds' script.
const KIT_CONTENT_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../fresnel_platform/examples/minigolf_kit/content"
);
/// The hole demo's own content, in the repository: the hole and its scripts.
const HOLE_CONTENT_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../fresnel_platform/examples/minigolf_hole/content"
);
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

/// The hole's content: the kit's packed pieces, the test scene's packed props, the hole's sounds (written by
/// [`sounds::write`] first), the kit's tuning and mixer, the holes and their scripts.
pub fn content() -> Result<VirtualFileSystem, Box<dyn Error>> {
    let mut content = content::mount(DEFAULT_CONTENT_DIR, "examples/minigolf_kit/main.rs")?;
    if let Err(problem) = content.mount_directory("test_scene", TEST_SCENE_CONTENT_DIR) {
        error!(
            "{problem}: render and pack the test scene's props first, as `examples/minigolf_hole/main.rs` explains"
        );
        return Err(problem.into());
    }
    sounds::mount(&mut content)?;
    content.mount_directory("minigolf_kit", KIT_CONTENT_DIR)?;
    content.mount_directory("minigolf_hole", HOLE_CONTENT_DIR)?;
    Ok(content)
}

/// The hole's app, ready to run, but for its scene, which the caller spawns: the ball, its aim and its camera, the
/// physics, the scripts, the sounds, the scorecard.
pub fn make() -> Result<App, Box<dyn Error>> {
    let settings = ProjectSettings::load(content::PROJECT_FILE)?;
    let mut app = App::new(AppSettings::new(SEED));
    app.add_input_stream::<Shot>();
    let mut bindings = Bindings::new();
    aim::bind(&mut bindings);
    camera::bind(&mut bindings);
    crate::reflect::bind(&mut bindings);
    bindings.bind_button(RESTART, ButtonInput::Key(KeyCode::Enter));
    bindings.bind_button(RESTART, ButtonInput::Gamepad(GamepadButton::Start));
    fresnel_input::add_actions(&mut app, bindings);
    let world = app.world_mut();
    world.insert_resource(content()?);
    world.insert_resource(Camera {
        target: TEE,
        view_height: VIEW_HEIGHT_M,
        ..Camera::for_project(&settings)
    });
    world.insert_resource(settings);
    look::insert(world);
    world.insert_resource(HoleCamera::default());
    world.insert_resource(crate::reflect::from_options(|name| {
        std::env::args()
            .find_map(|argument| Some(argument.strip_prefix(name)?.strip_prefix('=')?.to_owned()))
    }));
    world.insert_resource(ScreenText::new());
    world.insert_resource(Aim::default());
    let mut textures = fresnel_assets::Assets::<Texture>::new();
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
    schedule.add_system(world, stage, "demo.reflect", crate::reflect::control);
    schedule.add_system(world, stage, "demo.aim_view", aim_view::draw);
    schedule.add_system(world, stage, "demo.ball_size", ball::size_sprites);
    schedule.add_system(world, stage, "demo.scorecard", scorecard::draw);
    schedule.add_system(world, stage, "demo.listener", sounds::follow_camera);
    // After the systems and the scripts that play sounds and place the listener: heard in the same frame.
    sounds::add(&mut app)?;
    Ok(app)
}
