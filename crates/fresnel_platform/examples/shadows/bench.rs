//! The shadows demo's bench: a floor of ground tiles and, standing on it, casters of every kind the test scene
//! has (pillars, a barrel, a brazier with its fire, the metal ball on its pedestal), the test model walking past
//! the central pillar, and a lamp hanging in the air, which casts shadows like the brazier's fire.

use std::error::Error;

use fresnel_app::{App, Position};
use fresnel_assets::{Assets, PackedSprite, VirtualFileSystem};
use fresnel_core::math::{Vec2, Vec3};
use fresnel_render::{Color, PointLight};

use crate::patrol::{self, Line};
use crate::props::{BRAZIER_LIGHT, BRAZIER_LIGHT_HEIGHT_M, Prop, Props, TILE_M, tile_center};

/// Tiles along each side of the floor: wider than the view, so that panning shows no edge at first.
const FLOOR_TILES: i32 = 8;

/// Where the casters stand, in meters from the floor's center, and the heading they face, in degrees (0 faces
/// +Y, 90 faces +X). The camera looks towards +X +Y: what has a lower X + Y stands nearer.
const CASTERS: [(Prop, Vec2, f32); 7] = [
    (Prop::Pillar, Vec2::new(0.0, 0.0), 0.0),
    (Prop::Barrel, Vec2::new(-2.5, 1.0), 30.0),
    (Prop::Brazier, Vec2::new(2.5, 1.5), 0.0),
    (Prop::Ball, Vec2::new(-2.5, -2.0), 0.0),
    (Prop::Barrel, Vec2::new(1.5, -2.5), 120.0),
    // Near the view's bottom edge: pan down (S) to take it out of the view while its shadow stays in.
    (Prop::Pillar, Vec2::new(-3.0, -5.0), 0.0),
    (Prop::Barrel, Vec2::new(4.0, -1.0), 200.0),
];

/// The line the test model walks along: in front of the central pillar, then behind its shadow.
const WALK: Line = Line {
    center: Vec2::new(0.0, -1.2),
    direction: Vec2::X,
    half_length_m: 2.5,
};

/// The lamp: a bare bulb of 100 W, warm white, hanging between the central pillar and the barrel behind it.
const LAMP: PointLight = PointLight::new(Color::new(1.0, 0.85, 0.7), 1_500.0, 8.0).with_shadows();
/// Where the lamp hangs, in meters.
const LAMP_POSITION: Vec3 = Vec3::new(-1.3, 0.6, 1.2);

/// Spawns the floor, the casters, the brazier's fire, the lamp and the walking model.
pub fn spawn(
    app: &mut App,
    assets: &mut Assets<PackedSprite>,
    content: &VirtualFileSystem,
) -> Result<(), Box<dyn Error>> {
    let props = Props::load(assets, content)?;
    let world = app.world_mut();
    let corner = Vec2::splat(-TILE_M * FLOOR_TILES as f32 / 2.0);
    for column in 0..FLOOR_TILES {
        for row in 0..FLOOR_TILES {
            let center = tile_center(corner, (column, row));
            world.spawn((
                Position::new(center.extend(0.0)),
                props.still(Prop::Ground, 0.0),
            ));
        }
    }
    for (prop, at, heading_deg) in CASTERS {
        world.spawn((
            Position::new(at.extend(0.0)),
            props.still(prop, heading_deg),
        ));
        if prop == Prop::Brazier {
            world.spawn((
                Position::new(at.extend(BRAZIER_LIGHT_HEIGHT_M)),
                BRAZIER_LIGHT,
            ));
        }
    }
    world.spawn((Position::new(LAMP_POSITION), LAMP));
    patrol::spawn(world, assets, content, WALK)
}
