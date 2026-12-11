//! Mini golf kit demo: a hole assembled from the pieces of the test kit (`fresnel_tools test-kit`), each with its
//! collision exported from Blender, and that collision drawn over the sprites, colored by surface: felt green,
//! wood orange, stone grey (docs/asset-pipeline.md#collision).
//!
//! The hole is a scene, `examples/minigolf_kit/content/scenes/hole.scene.ron`: each piece placed on a grid of 1 m
//! tiles with its `Position`, turned by quarter turns with its `Turn`, drawn by its `AnimatedSprite` and colliding
//! through its `StaticCollider`. The collision must lie on the sprites: the felt's lines on the felt, the rails'
//! on the rails, the post's box around the post, the cup's ring around the hole; every turned piece's collision
//! turned with it. C hides the collision, or shows it again.
//!
//! The pieces' collision is baked into the hole's static world (`fresnel_physics::add_static_world`). A shot's
//! path runs from the tee towards the point of the hole under the cursor: a ball swept along the hole, sliding
//! along the felt and bouncing off the walls, each hit's normal drawn in the color of its surface. The normals
//! stand straight up across the seams between pieces and the diagonals of the felt, lean over the crest of the
//! hump, lie level against the rails and the post. P hides the path, or shows it again.
//!
//! The pieces are not in the repository: build, render and pack them first, from the workspace's root, with
//! Blender 4.5 (docs/asset-pipeline.md). Each `render` exports the piece's collision with the surfaces the demo's
//! content lists, and each `pack` carries it next to the sprite; in a shell such as Bash:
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
//! own content (the hole, the surfaces).
//!
//! **Hot reload**, with the `dev` feature: move or turn a piece in the hole's scene and save it, or change a piece
//! in Blender (or `crates/fresnel_tools/blender/test_kit.py` and build the kit again), render and pack it again
//! while the demo runs: the sprite and its collision change on screen together, and the shot's path follows the
//! new static world.

mod collision_view;
#[path = "../test_content/content.rs"]
mod content;
mod path_view;

use std::error::Error;

use fresnel_app::{App, AppSettings};
use fresnel_assets::{Assets, ProjectSettings, Scene, SceneSpawner, VirtualPath};
use fresnel_core::info;
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_core::math::Vec3;
use fresnel_input::Bindings;
use fresnel_jobs::JobSystem;
use fresnel_platform::WindowSettings;
use fresnel_render::{Camera, ClearColor, Color, Exposure};

/// Seed of the app; nothing in the demo is random.
const SEED: u64 = 0;

/// The content directory when the command line does not give one, where the pieces are packed.
const DEFAULT_CONTENT_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/minigolf_kit/content"
);
/// The demo's own content, in the repository: the hole and the surfaces.
const DEMO_CONTENT_DIR: &str =
    concat!(env!("CARGO_MANIFEST_DIR"), "/examples/minigolf_kit/content");
const HOLE: &str = "scenes/hole.scene.ron";

/// The middle of the hole, which the camera looks at, and the height of the view, in meters: the whole hole.
const HOLE_CENTER: Vec3 = Vec3::new(1.0, 2.0, 0.0);
const VIEW_HEIGHT_M: f32 = 5.0;
/// Exposure of the hole's dusk light (its scene's sun and sky).
const EV100: f32 = 2.5;
const BACKGROUND: Color = Color::new(0.01, 0.012, 0.02);

fn main() -> Result<(), Box<dyn Error>> {
    fresnel_core::log::init(LogConfig {
        filter: Filter::from_env_or(Filter::new(LevelFilter::Info))?,
        is_console_enabled: true,
        file: None,
    })?;
    let settings = ProjectSettings::load(content::PROJECT_FILE)?;
    let mut content = content::mount(DEFAULT_CONTENT_DIR, "examples/minigolf_kit/main.rs")?;
    content.mount_directory("minigolf_kit", DEMO_CONTENT_DIR)?;
    let mut scenes = Assets::<Scene>::new();
    let mut spawner = SceneSpawner::new();
    spawner.spawn(scenes.load(&content, &VirtualPath::new(HOLE)?));

    let jobs = JobSystem::new()?;
    let mut app = App::new(AppSettings::new(SEED));
    let mut bindings = Bindings::new();
    collision_view::bind(&mut bindings);
    path_view::bind(&mut bindings);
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
    // The static world, its collision meshes and the physics' scene components, before the scene spawns.
    fresnel_physics::add_static_world(&mut app);
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage("demo.presentation");
    // In this order: the collision view clears the lines the path view then adds to.
    schedule.add_system(world, stage, "demo.collision_view", collision_view::draw);
    schedule.add_system(world, stage, "demo.path_view", path_view::draw);

    info!("a mini golf hole of the test kit's pieces, with their collision");
    fresnel_platform::run(
        &mut app,
        &jobs,
        WindowSettings::new("Fresnel mini golf kit demo"),
    )?;
    Ok(())
}
