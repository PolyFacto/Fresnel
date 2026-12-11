//! Mini golf kit demo: a hole assembled from the pieces of the test kit (`fresnel_tools test-kit`), each with its
//! collision exported from Blender, and that collision drawn over the sprites, colored by surface: felt green,
//! wood orange, stone grey (docs/asset-pipeline.md#collision); and a glowing ball, aimed with the mouse or a gamepad
//! and shot along the hole (docs/architecture/input.md#aiming).
//!
//! The hole is a scene, `examples/minigolf_kit/content/scenes/hole.scene.ron`: each piece placed on a grid of 1 m
//! tiles with its `Position`, turned by quarter turns with its `Turn`, drawn by its `AnimatedSprite` and colliding
//! through its `StaticCollider`. The collision must lie on the sprites: the felt's lines on the felt, the rails'
//! on the rails, the post's box around the post, the cup's ring around the hole; every turned piece's collision
//! turned with it. C hides the collision, or shows it again.
//!
//! The pieces' collision is baked into the hole's static world, which the engine's ball rolls on
//! (`fresnel_physics::add_balls`, docs/architecture/physics.md#the-ball): it skids then rolls on the felt, slows,
//! bounces off the rails, climbs and runs down the hump, jumps from the kicker, drops into the cup when slow and runs
//! over it when fast, and comes to rest. It drops onto the tee first:
//!
//! | Mouse and keyboard | Gamepad | Does |
//! |---|---|---|
//! | Press near the ball, pull back, release | Left stick, then hold A / ✕ and release | Aims, then shoots: away from the cursor, as hard as it is pulled; or as far as the strength rose and fell while the button was held |
//! | Right click, Escape, or bring the cursor back onto the ball | B / ○ | Cancels the shot |
//! | R | Y / △ | Replays the last shot from its command: the ball goes back where it left from and is shot again |
//! | T | X / □ | Puts the ball back on the tee |
//! | P | | Shows or hides the path of the shot being aimed |
//! | O | | Adds an orb (a script) |
//! | L | | Sets a lamp down where the ball stands (a script) |
//! | B | | Drops a rain of balls all over the hole (a script), to hear many sounds at once |
//! | C | | Hides or shows the collision |
//!
//! The aim is a row of glowing beads, longer and warmer the stronger the shot, bending off every rail it meets at the
//! mirror angle: the strongest leaves at 5 m/s. The shot goes to the simulation as a command. The path of the shot
//! being aimed (P) is the simulation's own: the ball follows it exactly, each bounce marked in the color of its
//! surface. The log tells where the ball came to rest, and a replay where it came to rest again: the same place, bit
//! for bit.
//!
//! **Tuning**: the surfaces' values (`examples/minigolf_kit/content/physics/surfaces.ron`: sliding friction, rolling
//! resistance, restitution) and the ball's (`ball.ron` next to it: radius, gravity, substeps, rest), reloaded while
//! the demo runs with the `dev` feature: change a value, save, shoot again.
//!
//! The pieces are not in the repository: build, render and pack them first, from the workspace's root, with
//! Blender 4.5 (docs/asset-pipeline.md). Each `render` exports the piece's collision with the surfaces the demo's
//! content lists, and its shadow mesh, and each `pack` carries them next to the sprite; in a shell such as Bash:
//!
//! ```text
//! cargo run -p fresnel_tools -- test-kit target/minigolf_kit/models
//! for piece in straight start end turn slope ramp cup post; do
//!     cargo run -p fresnel_tools -- render target/minigolf_kit/models/$piece.blend --output target/minigolf_kit/$piece --project crates/fresnel_platform/examples/test_content/project.ron --surfaces crates/fresnel_platform/examples/minigolf_kit/content/physics/surfaces.ron
//!     cargo run -p fresnel_tools -- pack target/minigolf_kit/$piece --output target/minigolf_kit/content/sprites/$piece
//! done
//! ```
//!
//! Then run `cargo run -p fresnel_platform --example minigolf_kit --features dev [-- <content directory>]`: the
//! packed pieces are read from `target/minigolf_kit/content` unless another directory is given, over the demo's
//! own content (the hole, the surfaces, the ball).
//!
//! **Shadows**: the pieces cast through their shadow meshes (docs/decisions/0061-shadow-meshes.md), out of view
//! included, under the sun, the ball's light and the lit torches; the post and the flag, in `Decor`, cast on the
//! screen as before.
//!
//! **Scripts** (`scripting.rs`, `content/scripts/`): the hole's rules count the strokes; orbs, spawned and moved by a
//! script, circle the hole, O adding one; L sets a lamp down where the ball stands; the cup's trigger zone lights the
//! torches around the cup while a ball is in it. Edit a script and save it while the demo runs, with the `dev`
//! feature: it runs on with its state and the entities it made.
//!
//! **Sounds** (`sounds.rs`, `content/scripts/sounds.luau`, docs/architecture/audio.md#sounds-in-the-world): the
//! ball rolls, louder and higher the faster it goes, with the sound of the surface it rolls on, silent in the air;
//! it knocks on the rails and lands on the felt as hard as it hits them, clicks when shot and plonks into the cup;
//! a calm music (`music.rs`) plays quietly under it all.
//! Every sound is placed at its ball, heard from where the camera looks: on the left or the right of the screen,
//! fainter the farther. The rain (B) plays more sounds than the mixer's limit allows: the least important are cut.
//! The demo plays quietly, but mind the volume in headphones. The sounds are made by code at each start into
//! `target/minigolf_kit/sounds`; a file of the same name in `content/sounds/` replaces one, and the script and the
//! mixer (`content/audio/mixer.ron`) are tuned while the demo runs.
//!
//! **Hot reload**, with the `dev` feature: move or turn a piece in the hole's scene and save it, or change a piece
//! in Blender (or `crates/fresnel_tools/blender/test_kit.py` and build the kit again), render and pack it again
//! while the demo runs: the sprite and its collision change on screen together, and the shot's path follows the
//! new static world.

mod aim;
mod aim_path;
mod aim_view;
mod ball;
mod collision_view;
#[path = "../test_content/content.rs"]
mod content;
mod music;
mod path_view;
mod scripting;
mod sounds;
#[path = "../audio/synth.rs"]
mod synth;

use std::error::Error;

use fresnel_app::{App, AppSettings};
use fresnel_assets::{Assets, ProjectSettings, Scene, SceneSpawner, VirtualPath};
use fresnel_core::info;
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_core::math::{Vec2, Vec3};
use fresnel_input::Bindings;
use fresnel_jobs::JobSystem;
use fresnel_platform::WindowSettings;
use fresnel_render::{Camera, ClearColor, Color, Exposure, Texture};

use crate::aim::Aim;
use crate::ball::{BallCommand, ShotRecord};

/// Seed of the app; nothing in the demo is random.
const SEED: u64 = 0;

/// The content directory when the command line does not give one, where the pieces are packed.
const DEFAULT_CONTENT_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/minigolf_kit/content"
);
/// The demo's own content, in the repository: the hole, the surfaces and the ball.
const DEMO_CONTENT_DIR: &str =
    concat!(env!("CARGO_MANIFEST_DIR"), "/examples/minigolf_kit/content");
const HOLE: &str = "scenes/hole.scene.ron";
const BALL_SETTINGS: &str = "physics/ball.ron";
const SURFACES: &str = "physics/surfaces.ron";

/// The middle of the hole, which the camera looks at, and the height of the view, in meters: the whole hole.
const HOLE_CENTER: Vec3 = Vec3::new(1.0, 2.0, 0.0);
const VIEW_HEIGHT_M: f32 = 5.0;
/// Exposure of the hole's dusk light (its scene's sun and sky).
const EV100: f32 = 2.5;
const BACKGROUND: Color = Color::new(0.01, 0.012, 0.02);
/// Pixels across the disc the ball and the aim's beads are drawn with.
const DISC_PX: u32 = 32;

fn main() -> Result<(), Box<dyn Error>> {
    fresnel_core::log::init(LogConfig {
        filter: Filter::from_env_or(Filter::new(LevelFilter::Info))?,
        is_console_enabled: true,
        file: None,
    })?;
    let settings = ProjectSettings::load(content::PROJECT_FILE)?;
    let mut content = content::mount(DEFAULT_CONTENT_DIR, "examples/minigolf_kit/main.rs")?;
    sounds::mount(&mut content)?;
    content.mount_directory("minigolf_kit", DEMO_CONTENT_DIR)?;
    let mut scenes = Assets::<Scene>::new();
    let mut spawner = SceneSpawner::new();
    spawner.spawn(scenes.load(&content, &VirtualPath::new(HOLE)?));

    let jobs = JobSystem::new()?;
    let mut app = App::new(AppSettings::new(SEED));
    app.add_input_stream::<BallCommand>();
    let mut bindings = Bindings::new();
    aim::bind(&mut bindings);
    collision_view::bind(&mut bindings);
    path_view::bind(&mut bindings);
    scripting::bind(&mut bindings);
    fresnel_input::add_actions(&mut app, bindings);
    let world = app.world_mut();
    world.insert_resource(content);
    world.insert_resource(scenes);
    world.insert_resource(spawner);
    world.insert_resource(Camera {
        target: HOLE_CENTER,
        view_height: VIEW_HEIGHT_M,
        ..Camera::for_project(&settings)
    });
    world.insert_resource(settings);
    world.insert_resource(Exposure { ev100: EV100 });
    world.insert_resource(ClearColor(BACKGROUND));
    collision_view::insert(world);
    path_view::insert(world);
    world.insert_resource(Aim::default());
    world.insert_resource(ShotRecord::default());
    let mut textures = Assets::<Texture>::new();
    let disc = textures.add(disc()?);
    world.insert_resource(textures);
    ball::spawn(world, disc);
    aim_view::spawn(world, disc);
    // The ball, the static world it rolls on, its collision meshes and the physics' scene components, before the
    // scene spawns and before the demo's stages, which see the ball moved in their tick.
    fresnel_physics::add_balls(
        &mut app,
        &VirtualPath::new(BALL_SETTINGS)?,
        &VirtualPath::new(SURFACES)?,
    );
    scripting::add(&mut app)?;
    let (schedule, world) = app.input_mut();
    let stage = schedule.add_stage("demo.input");
    schedule.add_system(world, stage, "demo.send_shots", aim::send_shots);
    schedule.add_system(
        world,
        stage,
        "demo.send_demo_commands",
        aim::send_demo_commands,
    );
    let (schedule, world) = app.simulation_mut();
    let stage = schedule.add_stage("demo.ball");
    schedule.add_system(world, stage, "demo.ball", ball::simulate);
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage("demo.presentation");
    // In this order: the collision view clears the lines the path view then adds to.
    schedule.add_system(world, stage, "demo.collision_view", collision_view::draw);
    schedule.add_system(world, stage, "demo.path_view", path_view::draw);
    schedule.add_system(world, stage, "demo.aim_view", aim_view::draw);
    schedule.add_system(world, stage, "demo.ball_size", ball::size_sprites);
    schedule.add_system(world, stage, "demo.listener", sounds::follow_camera);
    // After the systems and the scripts that play sounds and place the listener: heard in the same frame.
    sounds::add(&mut app)?;

    scripting::write_type_definitions(&mut app)?;

    info!("a mini golf hole of the test kit's pieces, with their collision");
    fresnel_platform::run(
        &mut app,
        &jobs,
        WindowSettings::new("Fresnel mini golf kit demo"),
    )?;
    Ok(())
}

/// The disc the ball and the aim's beads are drawn with: white, opaque inside its circle, transparent outside, which
/// the sprites leave undrawn.
fn disc() -> Result<Texture, fresnel_render::Error> {
    let radius = DISC_PX as f32 / 2.0;
    Texture::from_fn(DISC_PX, DISC_PX, |x, y| {
        // Lossless: pixels of a small texture. Each pixel is sampled at its center.
        let offset = Vec2::new(x as f32, y as f32) + 0.5 - radius;
        let alpha = if offset.length() <= radius {
            u8::MAX
        } else {
            0
        };
        [u8::MAX, u8::MAX, u8::MAX, alpha]
    })
}
