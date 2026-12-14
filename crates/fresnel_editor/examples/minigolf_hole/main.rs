//! The engine's editor binary, on the test kit's hole (M6's mini golf demo, `fresnel_platform`'s
//! `examples/minigolf_hole`): the hole's scene in the scene view, lit as the game lights it, with the editor's panels
//! around it (ADR 0065).
//!
//! A game builds its editor the same way: the app as the game makes it, its components known to scene files, then
//! `fresnel_editor::run`. Here, the pieces' collision and the tags the hole's scripts find them by. Play (Ctrl+P)
//! plays the scene as edited in the hole's game, made by the demo's own `game.rs`: the ball, its aim, the camera,
//! the rules, the lights and the sounds, which play quietly (mind the volume in headphones).
//!
//! The pieces are not in the repository: build, render and pack them first, as the kit demo explains
//! (`crates/fresnel_platform/examples/minigolf_kit/main.rs`). Then run
//! `cargo run -p fresnel_editor --example minigolf_hole --release [-- <content directory>]`: the packed pieces are
//! read from `target/minigolf_kit/content` unless another directory is given. The layout of the panels is kept in
//! `target/minigolf_hole_editor/layout.ron`.
//!
//! To lay decals, pack the test scene's scorch mark into the kit's content too, after building the test scene's
//! models as `crates/fresnel_platform/examples/test_scene/main.rs` explains: it shows in the content browser, under
//! `sprites/scorch`, and dragging it into the scene view lays it as a decal (docs/editor.md#volumes-and-decals).
//!
//! ```text
//! cargo run -p fresnel_tools -- render target/test_scene/scorch.blend --output target/test_scene/scorch --project crates/fresnel_platform/examples/test_content/project.ron
//! cargo run -p fresnel_tools -- pack target/test_scene/scorch --output target/minigolf_kit/content/sprites/scorch --project crates/fresnel_platform/examples/test_content/project.ron
//! ```
//!
//! File › Project settings… edits the kit's project settings
//! (`crates/fresnel_platform/examples/test_content/project.ron`), which the pieces are rendered with.
//! A piece's Pack settings…, under its `AnimatedSprite` in the inspector, edits the settings written next to its
//! Blender model (`target/minigolf_kit/models/<piece>.pack.ron`): four directions, the kit's pieces turning by quarter
//! turns only.
//!
//! The hole's scene file (`crates/fresnel_platform/examples/minigolf_hole/content/scenes/course.scene.ron`), saved
//! by hand while the editor runs, changes in the view.

#[path = "../../../fresnel_platform/examples/minigolf_kit/aim.rs"]
mod aim;
#[path = "../../../fresnel_platform/examples/minigolf_kit/aim_path.rs"]
mod aim_path;
#[path = "../../../fresnel_platform/examples/minigolf_kit/aim_view.rs"]
mod aim_view;
#[path = "../../../fresnel_platform/examples/minigolf_kit/ball.rs"]
mod ball;
#[path = "../../../fresnel_platform/examples/minigolf_hole/camera.rs"]
mod camera;
#[path = "../../../fresnel_platform/examples/test_content/content.rs"]
mod content;
#[path = "../../../fresnel_platform/examples/minigolf_hole/game.rs"]
mod game;
#[path = "../../../fresnel_platform/examples/minigolf_hole/look.rs"]
mod look;
#[path = "../../../fresnel_platform/examples/minigolf_kit/music.rs"]
mod music;
#[path = "../../../fresnel_platform/examples/minigolf_hole/scorecard.rs"]
mod scorecard;
#[path = "../../../fresnel_platform/examples/minigolf_kit/sounds.rs"]
mod sounds;
#[path = "../../../fresnel_platform/examples/audio/synth.rs"]
mod synth;

use std::error::Error;

use fresnel_app::{App, AppSettings};
use fresnel_assets::{ProjectSettings, SceneRegistry, VirtualPath};
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_editor::EditorSettings;
use fresnel_jobs::JobSystem;
use fresnel_script::Tags;

/// Seed of the edited app: nothing draws from it while editing.
const SEED: u64 = 0;
/// Where the layout of the panels is kept between sessions.
const LAYOUT_FILE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/minigolf_hole_editor/layout.ron"
);

fn main() -> Result<(), Box<dyn Error>> {
    fresnel_core::log::init(LogConfig {
        filter: Filter::from_env_or(Filter::new(LevelFilter::Info))?,
        is_console_enabled: true,
        file: None,
    })?;
    sounds::write()?;
    let project = ProjectSettings::load(content::PROJECT_FILE)?;
    let mut registry = SceneRegistry::new();
    fresnel_physics::register_scene_components(&mut registry);
    registry.register::<Tags>();

    let jobs = JobSystem::new()?;
    let mut app = App::new(AppSettings::new(SEED));
    let world = app.world_mut();
    world.insert_resource(game::content()?);
    world.insert_resource(project);
    world.insert_resource(registry);
    look::insert(world);

    let mut settings = EditorSettings::new("Fresnel editor: mini golf hole", LAYOUT_FILE);
    settings.scene = Some(VirtualPath::new(game::HOLE)?);
    settings.game = Some(Box::new(game::make));
    settings.project_file = Some(content::PROJECT_FILE.into());
    fresnel_editor::run(&mut app, &jobs, settings)?;
    Ok(())
}
