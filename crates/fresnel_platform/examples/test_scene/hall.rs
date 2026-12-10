//! The hall of the test scene's demos: the props of the test scene, rendered in Blender and packed into atlases,
//! set out as a small hall. A floor of ground tiles, four stone pillars, two braziers with a fire's light over
//! each, the polished metal ball and barrels turned to several directions. Shared by `test_scene` and
//! `light_stress`.

use std::error::Error;

use fresnel_app::{App, Position};
use fresnel_assets::{Assets, PackedSprite, VirtualFileSystem};
use fresnel_core::info;
use fresnel_core::math::{Vec2, Vec3};
use fresnel_render::Color;

use crate::props::{BRAZIER_LIGHT, BRAZIER_LIGHT_HEIGHT_M, Prop, Props, TILE_M};

/// Tiles along each side of the floor.
const FLOOR_TILES: i32 = 6;
/// The zoom: meters of the world the window's height shows. The whole floor, pillars included.
pub const VIEW_HEIGHT_M: f32 = 11.0;

/// Background: almost black, linear. The hall stands in the dark.
pub const BACKGROUND: Color = Color::new(0.008, 0.008, 0.012);

/// Meters from the hall's center to the edge of its floor, along X and along Y.
pub const HALF_SIDE_M: f32 = TILE_M * FLOOR_TILES as f32 / 2.0;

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
pub fn tile_center(tile: (i32, i32)) -> Vec2 {
    crate::props::tile_center(Vec2::splat(-HALF_SIDE_M), tile)
}

/// Spawns the floor, then the props on it, with a fire's light over each brazier; logs what it spawned.
pub fn spawn(
    app: &mut App,
    assets: &mut Assets<PackedSprite>,
    content: &VirtualFileSystem,
) -> Result<(), Box<dyn Error>> {
    let props = Props::load(assets, content)?;
    let world = app.world_mut();
    for column in 0..FLOOR_TILES {
        for row in 0..FLOOR_TILES {
            let center = tile_center((column, row));
            world.spawn((
                Position::new(center.extend(0.0)),
                props.still(Prop::Ground, 0.0),
            ));
        }
    }
    for (prop, tile, heading_deg) in LAYOUT {
        let foot = tile_center(tile).extend(0.0);
        world.spawn((Position::new(foot), props.still(prop, heading_deg)));
        if prop == Prop::Brazier {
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
