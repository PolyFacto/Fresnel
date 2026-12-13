//! Decals demo (issue #102, ADR 0081): scorch marks laid on the test scene's hall, its back walls standing, lit by the
//! braziers' fires and a faint moon, the test model walking back and forth through a pillar.
//!
//! **Click** to lay a scorch mark on the floor under the cursor: it appears, glows with a few embers, then fades out
//! after 30 seconds. Near one of the back walls, the mark lies at the wall's foot, aimed at it 45° down: it covers the
//! floor and climbs the wall. One mark, larger, lies on the floor from the start and stays.
//!
//! | Key | Does |
//! |---|---|
//! | Left mouse button | Lays a scorch mark under the cursor |
//! | X | Clears the marks laid |
//! | Q | The next quality preset: Low lays the marks without their relief |
//! | A, M, C | The next anti-aliasing, the next mipmap bias, drifts the camera or stops it |
//! | F3 | The profiling overlay (`profiling` feature): the decals drawn (`render.decals`) and their pass's time |
//! | F4 | The debug views (`dev` feature); `Decals` draws each mark's box, and tints magenta what refuses decals |
//!
//! The marks must lie on the floor's flags and climb the walls as paint would, following the joints' relief, lit by
//! the fires as the stone around them (darker where the fires do not reach, the embers glowing in the dark); they
//! must never land on the walking model, which must look as it does without them; they must hold still on the
//! floor as the camera drifts, without shimmer, trail or seam.
//! At Low, the marks lose their relief but keep their color, matteness and embers.
//!
//! The props and the model are not in the repository: build, render and pack them first, from the workspace's
//! root, with Blender 4.5, as `examples/test_scene/main.rs` explains, then the wall and the scorch mark:
//!
//! ```text
//! cargo run -p fresnel_tools -- render target/test_scene/wall.blend --output target/test_scene/wall --project crates/fresnel_platform/examples/test_content/project.ron
//! cargo run -p fresnel_tools -- pack target/test_scene/wall --output target/test_scene/content/sprites/wall --project crates/fresnel_platform/examples/test_content/project.ron
//! cargo run -p fresnel_tools -- render target/test_scene/scorch.blend --output target/test_scene/scorch --project crates/fresnel_platform/examples/test_content/project.ron
//! cargo run -p fresnel_tools -- pack target/test_scene/scorch --output target/test_scene/content/sprites/scorch --project crates/fresnel_platform/examples/test_content/project.ron
//! ```
//!
//! Then run `cargo run -p fresnel_platform --example decals --release --features dev,profiling [-- <content
//! directory>]`: the content is read from `target/test_scene/content` unless another directory is given.

#[path = "../test_content/content.rs"]
mod content;
#[path = "../test_scene/hall.rs"]
mod hall;
mod marks;
#[path = "../test_content/patrol.rs"]
mod patrol;
#[path = "../test_content/props.rs"]
mod props;
#[path = "../test_content/scorch.rs"]
mod scorch;
#[path = "../test_scene/smoothing.rs"]
mod smoothing;

use std::error::Error;

use fresnel_app::{App, AppSettings, Position};
use fresnel_assets::{Assets, PackedSprite, ProjectSettings, VirtualFileSystem, VirtualPath};
use fresnel_core::info;
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_core::math::Vec2;
use fresnel_jobs::JobSystem;
use fresnel_platform::WindowSettings;
use fresnel_render::{
    AmbientLight, AnimatedSprite, Camera, ClearColor, Color, DirectionalLight, PostProcess,
};
use fresnel_volumes::{Volume, VolumeShape};

use crate::hall::{BACKGROUND, HALF_SIDE_M, VIEW_HEIGHT_M, tile_center};
use crate::marks::Wall;
use crate::patrol::Line;

/// Seed of the app; nothing in the demo is random.
const SEED: u64 = 0;
/// The content directory when the command line does not give one, where the props are packed.
const DEFAULT_CONTENT_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/test_scene/content"
);
/// The wall's description, in the content.
const WALL: &str = "sprites/wall/sprite.ron";
/// The wall's length and thickness, in meters (`WALL_LENGTH_M` and `WALL_THICKNESS_M` of the test scene's script).
const WALL_LENGTH_M: f32 = 4.0;
const WALL_THICKNESS_M: f32 = 0.2;
/// Walls along each back edge of the floor.
const WALLS_PER_EDGE: i32 = 3;

/// The tile of the pillar the model walks through, and the direction of the ground it walks along, both ways.
const PATROL_TILE: (i32, i32) = (4, 1);
const PATROL_DIRECTION: Vec2 = Vec2::X;
/// How far the model walks on each side of the pillar's center, in meters.
const PATROL_HALF_LENGTH_M: f32 = 2.0;

/// A faint moon, high, cold, and a dark night's sky: the braziers' fires light the hall.
const MOON: DirectionalLight = DirectionalLight {
    color: Color::new(0.6, 0.7, 1.0),
    illuminance_lux: 1.0,
    heading: 1.2,
    elevation: 0.9,
};
const NIGHT: AmbientLight = AmbientLight {
    sky: Color::new(0.3, 0.4, 0.7),
    ground: Color::new(0.2, 0.2, 0.2),
    illuminance_lux: 1.5,
};
/// The exposure of the hall at night, at ISO 100: set for the fires.
const EV100: f32 = 1.5;

/// The back walls, along the floor's edges at +Y and at +X: the wall sprites, and the faces the marks climb.
fn spawn_walls(
    app: &mut App,
    assets: &mut Assets<PackedSprite>,
    content: &VirtualFileSystem,
) -> Result<Vec<Wall>, Box<dyn Error>> {
    let wall = assets.load(content, &VirtualPath::new(WALL)?);
    let world = app.world_mut();
    // Their face on the floor's edge, their thickness beyond it.
    let behind_m = HALF_SIDE_M + WALL_THICKNESS_M / 2.0;
    // The direction into the wall, the heading the wall's sprite faces (into the hall), the heading into it.
    let faces = [(Vec2::Y, 180.0, 0.0), (Vec2::X, 270.0, 90.0)];
    for (into, facing_deg, _) in faces {
        let along = into.perp();
        for index in 0..WALLS_PER_EDGE {
            let offset_m = (index - WALLS_PER_EDGE / 2) as f32 * WALL_LENGTH_M;
            let center = into * behind_m + along * offset_m;
            let mut sprite = AnimatedSprite::new(wall, PackedSprite::STATIC_ANIMATION);
            sprite.heading = f32::to_radians(facing_deg);
            world.spawn((Position::new(center.extend(0.0)), sprite));
        }
    }
    Ok(faces
        .into_iter()
        .map(|(into, _, heading_deg)| Wall {
            into,
            offset_m: HALF_SIDE_M,
            heading_deg,
        })
        .collect())
}

fn add_systems(app: &mut App) {
    patrol::add_systems(app);
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage("demo.presentation");
    schedule.add_system(world, stage, "demo.marks", marks::control);
    schedule.add_system(world, stage, "demo.smoothing", smoothing::control);
    schedule.add_system(world, stage, "demo.drift_camera", smoothing::drift_camera);
}

fn main() -> Result<(), Box<dyn Error>> {
    fresnel_core::log::init(LogConfig {
        filter: Filter::from_env_or(Filter::new(LevelFilter::Info))?,
        is_console_enabled: true,
        file: None,
    })?;
    let settings = ProjectSettings::load(content::PROJECT_FILE)?;
    let content = content::mount(DEFAULT_CONTENT_DIR, "examples/decals/main.rs")?;
    let camera = Camera {
        view_height: VIEW_HEIGHT_M,
        ..Camera::for_project(&settings)
    };
    let mut sprites = Assets::<PackedSprite>::new();
    let jobs = JobSystem::new()?;
    let mut app = App::new(AppSettings::new(SEED));
    hall::spawn(&mut app, &mut sprites, &content)?;
    let walls = spawn_walls(&mut app, &mut sprites, &content)?;
    let scorch = scorch::load(&mut sprites, &content)?;
    let world = app.world_mut();
    world.spawn((MOON, NIGHT));
    world.spawn((
        Volume::new(VolumeShape::Everywhere),
        PostProcess::with_exposure(EV100),
    ));
    patrol::spawn(
        world,
        &mut sprites,
        &content,
        Line {
            center: tile_center(PATROL_TILE),
            direction: PATROL_DIRECTION,
            half_length_m: PATROL_HALF_LENGTH_M,
        },
    )?;
    marks::insert(world, scorch, (walls, HALF_SIDE_M));
    let mut bindings = fresnel_input::Bindings::new();
    marks::bind(&mut bindings);
    smoothing::bind(&mut bindings);
    fresnel_input::add_actions(&mut app, bindings);
    add_systems(&mut app);
    let world = app.world_mut();
    smoothing::insert(world, &camera);
    world.insert_resource(content);
    world.insert_resource(sprites);
    world.insert_resource(settings);
    world.insert_resource(camera);
    world.insert_resource(ClearColor(BACKGROUND));

    info!(
        "decals: click to lay a scorch mark, X to clear them, Q for the next quality preset, F4 for the debug views"
    );
    fresnel_platform::run(&mut app, &jobs, WindowSettings::new("Fresnel decals demo"))?;
    Ok(())
}
