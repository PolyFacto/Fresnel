//! The hall of the test scene's demos: the props of the test scene, rendered in Blender and packed into atlases,
//! set out as a small hall. A floor of ground tiles, four stone pillars, two braziers with a fire's light over
//! each, the polished metal ball and barrels turned to several directions. Shared by `test_scene` and
//! `light_stress`.

use std::error::Error;

use fresnel_app::{App, Position};
use fresnel_assets::{Assets, Handle, PackedSprite, VirtualFileSystem, VirtualPath};
use fresnel_core::info;
use fresnel_core::math::{Vec2, Vec3};
use fresnel_render::{AnimatedSprite, Color, PointLight};

/// Width of a ground tile, in meters: the period its stones repeat with (`TILE_PERIOD_M` of the test scene's
/// script).
const TILE_M: f32 = 2.0;
/// Tiles along each side of the floor.
const FLOOR_TILES: i32 = 6;
/// The zoom: meters of the world the window's height shows. The whole floor, pillars included.
pub const VIEW_HEIGHT_M: f32 = 11.0;

/// Background: almost black, linear. The hall stands in the dark.
pub const BACKGROUND: Color = Color::new(0.008, 0.008, 0.012);

/// Meters from the hall's center to the edge of its floor, along X and along Y.
pub const HALF_SIDE_M: f32 = TILE_M * FLOOR_TILES as f32 / 2.0;

/// The fire of a brazier: orange, as bright as a 60 W bulb.
const BRAZIER_LIGHT: PointLight = PointLight::new(Color::new(1.0, 0.55, 0.25), 800.0, 6.0);
/// Meters above a brazier's foot its light stands: amid the flames.
const BRAZIER_LIGHT_HEIGHT_M: f32 = 1.15;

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
pub fn tile_center((column, row): (i32, i32)) -> Vec2 {
    let corner = -HALF_SIDE_M;
    Vec2::new(column as f32 + 0.5, row as f32 + 0.5) * TILE_M + Vec2::splat(corner)
}

/// A static sprite: the one frame of `sprite`, seen facing `heading_deg`.
fn still(sprite: Handle<PackedSprite>, heading_deg: f32) -> AnimatedSprite {
    let mut still = AnimatedSprite::new(sprite, PackedSprite::STATIC_ANIMATION);
    still.heading = heading_deg.to_radians();
    still
}

/// Spawns the floor, then the props on it, with a fire's light over each brazier; logs what it spawned.
pub fn spawn(
    app: &mut App,
    assets: &mut Assets<PackedSprite>,
    content: &VirtualFileSystem,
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
    for (prop, tile, heading_deg) in LAYOUT {
        let foot = tile_center(tile).extend(0.0);
        world.spawn((
            Position::new(foot),
            still(props[prop as usize], heading_deg),
        ));
        if matches!(prop, Prop::Brazier) {
            let fire = foot + Vec3::Z * BRAZIER_LIGHT_HEIGHT_M;
            world.spawn((Position::new(fire), BRAZIER_LIGHT));
        }
    }
    info!(
        "the hall: {} ground tiles and {} props",
        FLOOR_TILES * FLOOR_TILES,
        LAYOUT.len()
    );
    Ok(())
}
