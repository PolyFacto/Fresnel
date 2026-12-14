//! Mini golf hole demo: holes assembled from the test kit's pieces, played from the tee to the cup with the mouse or
//! a gamepad (docs/decisions/0055-first-game-mini-golf-in-the-dark.md). Two holes, each a scene of
//! `examples/minigolf_hole/content/scenes`, in the engine's form, as the editor saves it
//! (`cargo run -p fresnel_editor --example minigolf_hole --release`): they hold no comments. The scripts find the tee,
//! the cup, the torches, their lanterns and the flag by their tags. Each piece is placed on a grid of 1 m tiles and
//! turned by quarter turns (`Turn`), with its collision, as in the kit demo (`examples/minigolf_kit`), whose ball,
//! aim and sounds the holes share.
//!
//! **The crypt** (`crypt.scene.ron`, played by default; M8's demo, issue #190): a course laid on the stone floor of a
//! crypt built from the test scene's props, its back walls standing, pillars along them, barrels stored in the
//! corners, every light of the engine in it. From the tee, the lane runs north over a kicker, turns east over a hump,
//! north, then west into the sanctuary, to the cup before a relic, a polished ball on its pedestal. Behind the tee,
//! the doorway lets in the night's cold light, low (an area light); over the sanctuary, a grate lets down a pale
//! green light (an area light), and the moon falls through a crack in the vault straight onto the cup (a spot light,
//! tagged `beam`), its cone seen in the haze, once the ball enters the sanctuary, through the moon's zone. Five
//! braziers are the torches: lit by the ball as it passes, flickering, their lights casting shadows, soot under them
//! (decals). The crypt has its global volume, its exposure, bloom, vignette
//! and a thin haze; the sanctuary its own, a box: mist lying on the floor, broken up by noise, where the torches glow,
//! and a colder, greener, paler grading. Two puddles (the test scene's `puddle`, a decal keeping most of the floor's
//! color, bringing its smoothness and flat normal) catch the torches' reflections; an old fire's scorch mark still
//! glows by the sanctuary.
//!
//! **The hole in the dark** (`course.scene.ron`, M6's prototype): no sun lights it but the glowing ball, its light
//! casting the rails' and the lanterns' shadows as it rolls; three lanterns, whose torches the ball lights when it
//! passes near them; and a faint light over the cup's flag. A fir stands inside the last bend: its stand-in casts its
//! shadow (`shadow: collision` in its pack settings, docs/decisions/0073-shadow-casting-setting.md), long across the
//! lanes from the lights around it.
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
//! The pieces and the props are not in the repository: build, render and pack the kit's pieces first, as the kit demo
//! explains (`examples/minigolf_kit/main.rs`), and the test scene's props, as `examples/test_scene/main.rs` explains,
//! with the wall (`examples/light_test/main.rs`), the scorch (`examples/decals/main.rs`) and the puddle:
//!
//! ```text
//! cargo run -p fresnel_tools -- render target/test_scene/puddle.blend --output target/test_scene/puddle --project crates/fresnel_platform/examples/test_content/project.ron
//! cargo run -p fresnel_tools -- pack target/test_scene/puddle --output target/test_scene/content/sprites/puddle --project crates/fresnel_platform/examples/test_content/project.ron
//! ```
//!
//! Then run
//! `cargo run -p fresnel_platform --example minigolf_hole --release --features dev [-- <content directory>]`: the
//! packed pieces are read from `target/minigolf_kit/content` unless another directory is given, the props from
//! `target/test_scene/content`. Another hole of the content plays with `--scene=<its path>`: the hole in the dark with
//! `-- --scene=scenes/course.scene.ron`, one built in the editor from the kit's prefabs (`content/prefabs`) with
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
#[path = "../light_test/reflect.rs"]
mod reflect;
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

    info!("a mini golf hole: from the tee to the cup");
    fresnel_platform::run(
        &mut app,
        &jobs,
        WindowSettings::new("Fresnel mini golf hole demo"),
    )?;
    Ok(())
}
