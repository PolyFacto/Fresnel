//! Test scene demo: the props of the test scene, rendered in Blender and packed into atlases, set out as a small
//! hall to develop lighting in. A floor of ground tiles, four stone pillars, two braziers, the polished metal ball
//! and barrels turned to several directions.
//!
//! Only the props' albedo shows, unlit, until the G-buffer ([issue #76](https://github.com/PolyFacto/Fresnel/issues/76)).
//! The floor must show no seam between its tiles, and every prop must stand on it whole.
//!
//! The props are not in the repository: build, render and pack them first, from the workspace's root, with
//! Blender 4.5 (docs/asset-pipeline.md):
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
//! ```
//!
//! Then run `cargo run -p fresnel_platform --example test_scene --features dev [-- <content directory>]`: the
//! content is read from `target/test_scene/content` unless another directory is given.
//!
//! **Hot reload**, with the `dev` feature: change a prop in Blender (or `crates/fresnel_tools/blender/test_scene.py`
//! and build it again), render and pack it again while the demo runs: every copy of it changes on screen.

#[path = "../test_content/content.rs"]
mod content;

use std::error::Error;

use fresnel_app::{App, AppSettings, Position};
use fresnel_assets::{
    Assets, Handle, PackedSprite, ProjectSettings, VirtualFileSystem, VirtualPath,
};
use fresnel_core::info;
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_core::math::Vec2;
use fresnel_jobs::JobSystem;
use fresnel_platform::WindowSettings;
use fresnel_render::{AnimatedSprite, Camera, ClearColor, Color};

/// Seed of the app; nothing in the demo is random.
const SEED: u64 = 0;

/// The content directory when the command line does not give one, where the props are packed.
const DEFAULT_CONTENT_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/test_scene/content"
);

/// Width of a ground tile, in meters: the period its stones repeat with (`TILE_PERIOD_M` of the test scene's
/// script).
const TILE_M: f32 = 2.0;
/// Tiles along each side of the floor.
const FLOOR_TILES: i32 = 6;
/// How far a prop stands from its tile's center, in meters, towards the camera. Until per-pixel depth (#76),
/// sprites are drawn from the farthest anchor to the nearest: a tile whose center lay nearer the camera than the
/// prop standing on it would be drawn over the prop's foot.
const PROP_NEARER_M: f32 = 0.3;
/// The zoom: meters of the world the window's height shows. The whole floor, pillars included.
const VIEW_HEIGHT_M: f32 = 11.0;

/// Background: almost black, linear. The hall stands in the dark.
const BACKGROUND: Color = Color::new(0.008, 0.008, 0.012);

/// A prop of the test scene, by the name it is packed under (`content/sprites/<name>/sprite.ron`).
#[derive(Clone, Copy)]
enum Prop {
    Pillar,
    Brazier,
    Ball,
    Barrel,
}

impl Prop {
    const ALL: [Self; 4] = [Self::Pillar, Self::Brazier, Self::Ball, Self::Barrel];

    fn description(self) -> &'static str {
        match self {
            Self::Pillar => "sprites/pillar/sprite.ron",
            Self::Brazier => "sprites/brazier/sprite.ron",
            Self::Ball => "sprites/ball/sprite.ron",
            Self::Barrel => "sprites/barrel/sprite.ron",
        }
    }
}

/// The ground tiles' description, in the content.
const GROUND: &str = "sprites/ground/sprite.ron";

/// Where the props stand: the tile (column and row from the floor's corner at -X -Y), and the heading they face,
/// in degrees (0 faces +Y, 90 faces +X).
const LAYOUT: [(Prop, (i32, i32), f32); 11] = [
    (Prop::Pillar, (1, 1), 0.0),
    (Prop::Pillar, (4, 1), 0.0),
    (Prop::Pillar, (1, 4), 0.0),
    (Prop::Pillar, (4, 4), 0.0),
    (Prop::Brazier, (2, 4), 0.0),
    (Prop::Brazier, (4, 2), 60.0),
    (Prop::Ball, (2, 3), 0.0),
    (Prop::Barrel, (0, 3), 0.0),
    (Prop::Barrel, (0, 4), 40.0),
    (Prop::Barrel, (1, 5), 100.0),
    (Prop::Barrel, (5, 0), 200.0),
];

/// The center of a tile of the floor, centered on the origin.
fn tile_center((column, row): (i32, i32)) -> Vec2 {
    let corner = -TILE_M * FLOOR_TILES as f32 / 2.0;
    Vec2::new(column as f32 + 0.5, row as f32 + 0.5) * TILE_M + Vec2::splat(corner)
}

/// A static sprite: the one frame of `sprite`, seen facing `heading_deg`.
fn still(sprite: Handle<PackedSprite>, heading_deg: f32) -> AnimatedSprite {
    let mut still = AnimatedSprite::new(sprite, PackedSprite::STATIC_ANIMATION);
    still.heading = heading_deg.to_radians();
    still
}

/// Spawns the floor, then the props on it.
fn populate(
    app: &mut App,
    assets: &mut Assets<PackedSprite>,
    content: &VirtualFileSystem,
    camera: &Camera,
) -> Result<(), Box<dyn Error>> {
    let ground = assets.load(content, &VirtualPath::new(GROUND)?);
    let mut props = Vec::with_capacity(Prop::ALL.len());
    for prop in Prop::ALL {
        props.push(assets.load(content, &VirtualPath::new(prop.description())?));
    }
    let world = app.world_mut();
    for column in 0..FLOOR_TILES {
        for row in 0..FLOOR_TILES {
            let center = tile_center((column, row));
            world.spawn((Position::new(center.extend(0.0)), still(ground, 0.0)));
        }
    }
    // Up the screen, along the ground: away from the camera.
    let away = camera.angle.ground_direction(Vec2::Y);
    for (prop, tile, heading_deg) in LAYOUT {
        let at = tile_center(tile) - away * PROP_NEARER_M;
        world.spawn((
            Position::new(at.extend(0.0)),
            still(props[prop as usize], heading_deg),
        ));
    }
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
    populate(&mut app, &mut sprites, &content, &camera)?;
    let world = app.world_mut();
    world.insert_resource(content);
    world.insert_resource(sprites);
    world.insert_resource(settings);
    world.insert_resource(camera);
    world.insert_resource(ClearColor(BACKGROUND));

    info!(
        "the test scene: {} ground tiles and {} props",
        FLOOR_TILES * FLOOR_TILES,
        LAYOUT.len()
    );
    fresnel_platform::run(
        &mut app,
        &jobs,
        WindowSettings::new("Fresnel test scene demo"),
    )?;
    Ok(())
}
