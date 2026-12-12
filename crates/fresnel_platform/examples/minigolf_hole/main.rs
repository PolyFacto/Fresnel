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
//! the ball lights when it passes near them, their light staying on; and a faint light over the cup's flag. A fir
//! stands inside the last bend, between the second lantern and the cup: its stand-in casts its shadow
//! (`shadow: collision` in its pack settings, docs/decisions/0073-shadow-casting-setting.md), long across the lanes
//! from the lights around it.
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
//! glow, the flag's light. The scene owns the torches', the lanterns' and the flag's lights, as the editor sets them:
//! the script only scales their brightness (docs/architecture/scripting.md). The score is the `Scorecard` component
//! the rules write, drawn by the demo with the engine's screen text (`scorecard.rs`) until the game UI exists. The
//! **camera** follows the ball, gliding after it (`camera.rs`). The game is made in `game.rs`, which the engine's
//! editor plays too (Play mode).
//!
//! **Edited while it runs**, with the `dev` feature: the scripts (the par, the penalty, the torches' flicker...), the
//! hole's scene (move a piece, a lantern, the cup, change a torch's color), the ball's and the surfaces' tuning and the mixer, which are
//! the kit demo's (`examples/minigolf_kit/content/physics`, `audio/mixer.ron`), and the sounds' script
//! (`examples/minigolf_kit/content/scripts/sounds.luau`). The sounds play quietly, but mind the volume in headphones.
//!
//! The pieces are not in the repository: build, render and pack them first, as the kit demo explains
//! (`examples/minigolf_kit/main.rs`). Then run
//! `cargo run -p fresnel_platform --example minigolf_hole --release --features dev [-- <content directory>]`: the
//! packed pieces are read from `target/minigolf_kit/content` unless another directory is given. Another hole of the
//! content, built in the editor from the kit's prefabs (`content/prefabs`), plays with `--scene=<its path>`:
//! `-- --scene=scenes/hole_2.scene.ron`.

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
mod game;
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

use fresnel_assets::{Assets, Scene, SceneSpawner, VirtualFileSystem, VirtualPath};
use fresnel_core::info;
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_jobs::JobSystem;
use fresnel_platform::WindowSettings;

/// The demo's name: its outputs go to `target/minigolf_hole`.
const DEMO: &str = "minigolf_hole";
/// The command line's option playing another scene of the content than the hole: `--scene=scenes/hole_2.scene.ron`.
const SCENE_OPTION: &str = "--scene=";

fn main() -> Result<(), Box<dyn Error>> {
    fresnel_core::log::init(LogConfig {
        filter: Filter::from_env_or(Filter::new(LevelFilter::Info))?,
        is_console_enabled: true,
        file: None,
    })?;
    sounds::write()?;
    let jobs = JobSystem::new()?;
    let mut app = game::make()?;
    let world = app.world_mut();
    let mut scenes = world.remove_resource::<Assets<Scene>>().unwrap_or_default();
    let mut spawner = world.remove_resource::<SceneSpawner>().unwrap_or_default();
    let content = world
        .resource::<VirtualFileSystem>()
        .ok_or("the game holds its content")?;
    let hole = std::env::args()
        .find_map(|arg| arg.strip_prefix(SCENE_OPTION).map(str::to_owned))
        .unwrap_or_else(|| game::HOLE.to_owned());
    spawner.spawn(scenes.load(content, &VirtualPath::new(hole)?));
    world.insert_resource(scenes);
    world.insert_resource(spawner);

    type_definitions::write(&mut app, DEMO)?;

    info!("a mini golf hole in the dark: from the tee to the cup");
    fresnel_platform::run(
        &mut app,
        &jobs,
        WindowSettings::new("Fresnel mini golf hole demo"),
    )?;
    Ok(())
}
