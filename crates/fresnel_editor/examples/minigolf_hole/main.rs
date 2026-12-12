//! The engine's editor binary, on the test kit's hole (M6's mini golf demo, `fresnel_platform`'s
//! `examples/minigolf_hole`): the hole's scene in the scene view, lit as the game lights it, with the editor's panels
//! around it (ADR 0065).
//!
//! A game builds its editor the same way: the app as the game makes it, its components known to scene files, then
//! `fresnel_editor::run`. Here, the pieces' collision and the tags the hole's scripts find them by.
//!
//! The pieces are not in the repository: build, render and pack them first, as the kit demo explains
//! (`crates/fresnel_platform/examples/minigolf_kit/main.rs`). Then run
//! `cargo run -p fresnel_editor --example minigolf_hole --release [-- <content directory>]`: the packed pieces are
//! read from `target/minigolf_kit/content` unless another directory is given. The layout of the panels is kept in
//! `target/minigolf_hole_editor/layout.ron`.
//!
//! The hole's scene file (`crates/fresnel_platform/examples/minigolf_hole/content/scenes/course.scene.ron`), saved
//! by hand while the editor runs, changes in the view.

#[path = "../../../fresnel_platform/examples/test_content/content.rs"]
mod content;
#[path = "../../../fresnel_platform/examples/minigolf_hole/look.rs"]
mod look;

use std::error::Error;

use fresnel_app::{App, AppSettings};
use fresnel_assets::{ProjectSettings, SceneRegistry, VirtualPath};
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_editor::EditorSettings;
use fresnel_jobs::JobSystem;
use fresnel_script::Tags;

/// Seed of the app: nothing draws from it while editing.
const SEED: u64 = 0;
/// The content directory when the command line does not give one, where the kit's pieces are packed.
const DEFAULT_CONTENT_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/minigolf_kit/content"
);
/// The hole demo's own content, in the repository: the hole's scene.
const HOLE_CONTENT_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../fresnel_platform/examples/minigolf_hole/content"
);
const HOLE: &str = "scenes/course.scene.ron";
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
    let project = ProjectSettings::load(content::PROJECT_FILE)?;
    let mut files = content::mount(
        DEFAULT_CONTENT_DIR,
        "crates/fresnel_platform/examples/minigolf_kit/main.rs",
    )?;
    files.mount_directory("minigolf_hole", HOLE_CONTENT_DIR)?;
    let mut registry = SceneRegistry::new();
    fresnel_physics::register_scene_components(&mut registry);
    registry.register::<Tags>();

    let jobs = JobSystem::new()?;
    let mut app = App::new(AppSettings::new(SEED));
    let world = app.world_mut();
    world.insert_resource(files);
    world.insert_resource(project);
    world.insert_resource(registry);
    look::insert(world);

    let mut settings = EditorSettings::new("Fresnel editor: mini golf hole", LAYOUT_FILE);
    settings.scene = Some(VirtualPath::new(HOLE)?);
    fresnel_editor::run(&mut app, &jobs, settings)?;
    Ok(())
}
