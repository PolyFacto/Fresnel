//! Test scene demo: the props of the test scene, rendered in Blender and packed into atlases, set out as a small
//! hall to develop lighting in. A floor of ground tiles, four stone pillars, two braziers, the polished metal ball
//! and barrels turned to several directions; the test model walks back and forth through a pillar.
//!
//! The hall is lit (docs/architecture/rendering.md#lighting): a sun turning around it, the sky's and ground's
//! ambient light, a fire over each brazier, and a light following the cursor. L changes the time of day (dusk,
//! night, day), the up and down arrows the exposure, T the tonemapper (AgX or ACES filmic), B the bloom's intensity
//! (then off), R its resolution (half or a quarter of the screen's). A goes to the next anti-aliasing (TAA, off,
//! FXAA, SMAA), M to the next mipmap bias (0, steadier, sharper, then the full size alone), C drifts the camera or stops
//! it. Polished metal must shine, rough stone not; the fires must glow and roll
//! off toward white, a soft glow around them and around the model's eyes, without flickering as the model walks;
//! nothing must go black where only the ambient light falls, and the dark gradients must show no bands. Sprites'
//! silhouettes must be smooth with SMAA and FXAA, still and moving, and the fine detail inside them (the pillars'
//! flutes, the barrels' staves, the floor's joints) must not shimmer as the camera drifts, nor their edges show
//! colored fringes. With TAA the fine detail and the ball's highlight must also hold steady, and nothing may trail
//! behind the walking model, its changing frames or the cursor's light.
//!
//! The floor must show no seam between its tiles, every prop must stand on it whole, and the walking model must
//! cut into the pillar it crosses pixel by pixel. With the `dev` feature, F4 shows the light alone, the lights per
//! tile, each layer of the G-buffer, the bloom alone, then each pixel's motion, in turn
//! (docs/architecture/rendering.md#debug-view).
//!
//! The props and the model are not in the repository: build, render and pack them first, from the workspace's
//! root, with Blender 4.5 (docs/asset-pipeline.md):
//!
//! ```text
//! cargo run -p fresnel_tools -- test-scene target/test_scene
//! cargo run -p fresnel_tools -- render target/test_scene/ground.blend --output target/test_scene/ground --project crates/fresnel_platform/examples/test_content/project.ron
//! cargo run -p fresnel_tools -- render target/test_scene/pillar.blend --output target/test_scene/pillar --project crates/fresnel_platform/examples/test_content/project.ron
//! cargo run -p fresnel_tools -- render target/test_scene/brazier.blend --output target/test_scene/brazier --project crates/fresnel_platform/examples/test_content/project.ron
//! cargo run -p fresnel_tools -- render target/test_scene/ball.blend --output target/test_scene/ball --project crates/fresnel_platform/examples/test_content/project.ron
//! cargo run -p fresnel_tools -- render target/test_scene/barrel.blend --output target/test_scene/barrel --project crates/fresnel_platform/examples/test_content/project.ron
//! cargo run -p fresnel_tools -- pack target/test_scene/ground --output target/test_scene/content/sprites/ground
//! cargo run -p fresnel_tools -- pack target/test_scene/pillar --output target/test_scene/content/sprites/pillar
//! cargo run -p fresnel_tools -- pack target/test_scene/brazier --output target/test_scene/content/sprites/brazier
//! cargo run -p fresnel_tools -- pack target/test_scene/ball --output target/test_scene/content/sprites/ball
//! cargo run -p fresnel_tools -- pack target/test_scene/barrel --output target/test_scene/content/sprites/barrel
//! cargo run -p fresnel_tools -- test-model target/test_model.blend
//! cargo run -p fresnel_tools -- render target/test_model.blend --output target/test_model --project crates/fresnel_platform/examples/test_content/project.ron
//! cargo run -p fresnel_tools -- pack target/test_model --output target/test_scene/content/sprites/test_model
//! ```
//!
//! Then run `cargo run -p fresnel_platform --example test_scene --features dev [-- <content directory>]`: the
//! content is read from `target/test_scene/content` unless another directory is given.
//!
//! **Hot reload**, with the `dev` feature: change a prop in Blender (or `crates/fresnel_tools/blender/test_scene.py`
//! and build it again), render and pack it again while the demo runs: every copy of it changes on screen.

#[path = "../test_content/content.rs"]
mod content;
mod hall;
mod lighting;
#[path = "../test_content/props.rs"]
mod props;
mod smoothing;

use std::error::Error;

use fresnel_app::{App, AppSettings, Position, SimulationTime};
use fresnel_assets::{Assets, PackedSprite, ProjectSettings, VirtualFileSystem, VirtualPath};
use fresnel_core::info;
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_core::math::Vec2;
use fresnel_ecs::{Component, Query, Res};
use fresnel_jobs::JobSystem;
use fresnel_platform::WindowSettings;
use fresnel_render::{AnimatedSprite, Camera, ClearColor};

use crate::hall::{BACKGROUND, VIEW_HEIGHT_M, tile_center};

/// Seed of the app; nothing in the demo is random.
const SEED: u64 = 0;

/// The content directory when the command line does not give one, where the props are packed.
const DEFAULT_CONTENT_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/test_scene/content"
);

/// The test model's description, in the content, and the animation it plays.
const MODEL: &str = "sprites/test_model/sprite.ron";
const WALK: &str = "walk";

/// The tile of the pillar the model walks through, and the direction of the ground it walks along, both ways.
const PATROL_TILE: (i32, i32) = (4, 1);
const PATROL_DIRECTION: Vec2 = Vec2::X;
/// How far the model walks on each side of the pillar's center, in meters.
const PATROL_HALF_LENGTH_M: f32 = 2.0;
/// Walking speed of the model, in meters per second: a person's.
const WALK_SPEED_M_PER_S: f32 = 1.4;

/// The model walking back and forth along a line of the ground.
struct Patrol {
    /// The middle of the line.
    center: Vec2,
    /// The unit direction of the ground it walks towards now.
    heading: Vec2,
}
impl Component for Patrol {}

/// Simulation: walks the model along its line, turning back at each end.
fn patrol(time: Res<SimulationTime>, mut walkers: Query<(&mut Position, &mut Patrol)>) {
    let step_m = WALK_SPEED_M_PER_S * time.step_secs();
    for (position, patrol) in walkers.iter_mut() {
        let walked = position.current.truncate() + patrol.heading * step_m;
        if (walked - patrol.center).dot(patrol.heading) >= PATROL_HALF_LENGTH_M {
            patrol.heading = -patrol.heading;
        }
        position.current = walked.extend(0.0);
    }
}

/// Presentation: the model faces where it walks.
fn face_patrol(mut walkers: Query<(&Patrol, &mut AnimatedSprite)>) {
    for (patrol, sprite) in walkers.iter_mut() {
        sprite.face(patrol.heading);
    }
}

fn add_systems(app: &mut App) {
    let (schedule, world) = app.simulation_mut();
    let stage = schedule.add_stage("demo.simulation");
    schedule.add_system(world, stage, "demo.patrol", patrol);

    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage("demo.presentation");
    schedule.add_system(world, stage, "demo.face_patrol", face_patrol);
    schedule.add_system(world, stage, "demo.lighting", lighting::control);
    schedule.add_system(
        world,
        stage,
        "demo.tonemapping",
        lighting::switch_tonemapping,
    );
    schedule.add_system(world, stage, "demo.bloom", lighting::switch_bloom);
    schedule.add_system(world, stage, "demo.turn_sun", lighting::turn_sun);
    schedule.add_system(world, stage, "demo.follow_cursor", lighting::follow_cursor);
    schedule.add_system(world, stage, "demo.smoothing", smoothing::control);
    schedule.add_system(world, stage, "demo.drift_camera", smoothing::drift_camera);
}

/// Spawns the hall, its lights, then the walking model.
fn populate(
    app: &mut App,
    assets: &mut Assets<PackedSprite>,
    content: &VirtualFileSystem,
) -> Result<(), Box<dyn Error>> {
    hall::spawn(app, assets, content)?;
    let model = assets.load(content, &VirtualPath::new(MODEL)?);
    let world = app.world_mut();
    lighting::spawn(world);
    let center = tile_center(PATROL_TILE);
    world.spawn((
        Position::new(center.extend(0.0)),
        Patrol {
            center,
            heading: PATROL_DIRECTION,
        },
        AnimatedSprite::new(model, WALK),
    ));
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    fresnel_core::log::init(LogConfig {
        filter: Filter::from_env_or(Filter::new(LevelFilter::Info))?,
        is_console_enabled: true,
        file: None,
    })?;
    let settings = ProjectSettings::load(content::PROJECT_FILE)?;
    let content = content::mount(DEFAULT_CONTENT_DIR, "examples/test_scene/main.rs")?;
    let camera = Camera {
        view_height: VIEW_HEIGHT_M,
        ..Camera::for_project(&settings)
    };
    let mut sprites = Assets::<PackedSprite>::new();
    let jobs = JobSystem::new()?;
    let mut app = App::new(AppSettings::new(SEED));
    populate(&mut app, &mut sprites, &content)?;
    let mut bindings = lighting::bindings();
    smoothing::bind(&mut bindings);
    fresnel_input::add_actions(&mut app, bindings);
    add_systems(&mut app);
    let world = app.world_mut();
    world.insert_resource(content);
    world.insert_resource(sprites);
    world.insert_resource(settings);
    smoothing::insert(world, &camera);
    world.insert_resource(camera);
    world.insert_resource(ClearColor(BACKGROUND));

    info!("the test scene: the test model walking through a pillar, lit");
    fresnel_platform::run(
        &mut app,
        &jobs,
        WindowSettings::new("Fresnel test scene demo"),
    )?;
    Ok(())
}
