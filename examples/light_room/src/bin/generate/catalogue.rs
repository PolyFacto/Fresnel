//! What the generator renders: the projection of the demo, its primitives and their materials.

use fresnel_engine::math::glam::DVec3;
use fresnel_engine::prelude::{IsoProjection, Vec2};
use fresnel_engine::render::Orientation;

use crate::shapes::Shape;

/// The size of a tile on the screen, in reference pixels: the one of the other demos.
const TILE_SIZE_PX: Vec2 = Vec2::new(128.0, 64.0);
/// How many reference pixels one unit of height raises a point by.
const HEIGHT_PX_PER_UNIT: f32 = 64.0;

/// How thick a floor tile is, below its top face, in world units.
const FLOOR_THICKNESS: f64 = 0.125;
/// How thick a wall piece is, across its length, in world units.
const WALL_THICKNESS: f64 = 0.25;
/// How high a wall piece is, in world units.
const WALL_HEIGHT: f64 = 2.0;
/// The radius of the capsule, in world units.
const CAPSULE_RADIUS: f64 = 0.25;
/// How high the capsule is, its rounded ends included, in world units.
const CAPSULE_HEIGHT: f64 = 1.0;

/// The isometric projection of the demo.
pub(crate) fn projection() -> IsoProjection {
    IsoProjection::new(TILE_SIZE_PX, HEIGHT_PX_PER_UNIT)
}

/// A primitive rendered into a sprite.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Primitive {
    /// The start of the names of its files.
    pub(crate) name: &'static str,
    pub(crate) shape: Shape,
    /// How its sprite stands in the world. Its anchor is the centre of its base, or of its top
    /// face for a flat one.
    pub(crate) orientation: Orientation,
}

/// The primitives of the demo, each one tile wide at most.
pub(crate) fn primitives() -> [Primitive; 7] {
    let half = 0.5;
    let upright = |name, shape| Primitive {
        name,
        shape,
        orientation: Orientation::Upright,
    };
    [
        // A floor tile is a box whose top face is the ground: its position is the one of the
        // ground, and its sides show below it.
        Primitive {
            name: "floor",
            shape: Shape::Box {
                centre: DVec3::new(0.0, 0.0, -FLOOR_THICKNESS / 2.0),
                half_size: DVec3::new(half, half, FLOOR_THICKNESS / 2.0),
            },
            orientation: Orientation::Flat,
        },
        upright(
            "wall_x",
            Shape::Box {
                centre: DVec3::new(0.0, 0.0, WALL_HEIGHT / 2.0),
                half_size: DVec3::new(half, WALL_THICKNESS / 2.0, WALL_HEIGHT / 2.0),
            },
        ),
        upright(
            "wall_y",
            Shape::Box {
                centre: DVec3::new(0.0, 0.0, WALL_HEIGHT / 2.0),
                half_size: DVec3::new(WALL_THICKNESS / 2.0, half, WALL_HEIGHT / 2.0),
            },
        ),
        upright(
            "cube",
            Shape::Box {
                centre: DVec3::new(0.0, 0.0, half),
                half_size: DVec3::splat(half),
            },
        ),
        upright(
            "sphere",
            Shape::Sphere {
                centre: DVec3::new(0.0, 0.0, half),
                radius: half,
            },
        ),
        upright(
            "cylinder",
            Shape::Cylinder {
                radius: half,
                bottom: 0.0,
                top: 1.0,
            },
        ),
        upright(
            "capsule",
            Shape::Capsule {
                radius: CAPSULE_RADIUS,
                bottom: 0.0,
                top: CAPSULE_HEIGHT,
            },
        ),
    ]
}

/// The material of a primitive: the colour of its image and the values of its ORM map.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Material {
    /// The end of the names of its files.
    pub(crate) name: &'static str,
    /// The base colour, in sRGB.
    pub(crate) color: [u8; 3],
    /// The roughness, from `0`, a mirror, to `255`, fully rough.
    pub(crate) roughness: u8,
    /// The metallic, from `0`, not metallic, to `255`, a metal.
    pub(crate) metallic: u8,
}

/// The light grey of the materials that are not metallic: the same for both, so that only the
/// roughness tells them apart.
const LIGHT_GREY: [u8; 3] = [200, 200, 200];
/// The base colour of gold, `(1.0, 0.766, 0.336)` in linear values, in sRGB.
const GOLD: [u8; 3] = [255, 227, 157];

/// The materials every primitive comes in.
pub(crate) const MATERIALS: [Material; 3] = [
    // A roughness of 0.9.
    Material {
        name: "rough",
        color: LIGHT_GREY,
        roughness: 230,
        metallic: 0,
    },
    // A roughness of 0.15, a polished surface.
    Material {
        name: "smooth",
        color: LIGHT_GREY,
        roughness: 38,
        metallic: 0,
    },
    // A roughness of 0.3, a brushed metal.
    Material {
        name: "metal",
        color: GOLD,
        roughness: 77,
        metallic: u8::MAX,
    },
];
