//! The worlds and the tuning the ball's tests roll it with: flat floors, a wall, a rail, slopes, made in code so
//! that their figures are simple, and the tests' own ball and surfaces (`content.rs`).

use std::num::NonZeroU32;

use fresnel_app::Turn;
use fresnel_assets::{CollisionMesh, CollisionTriangle, SurfaceValues};
use fresnel_core::math::Vec3;
use fresnel_physics::{BallTuning, PlacedMesh, StaticWorld};

use crate::content::{settings, surfaces};
use crate::kit::BALL_RADIUS_M;
/// Half the side of the flat floors, in meters: farther than any test rolls.
const FLOOR_HALF_SIDE_M: f32 = 20.0;
/// Where the wall of [`walled`] stands along X, in meters.
pub const WALL_X_M: f32 = 1.0;
/// Height of the wall of [`walled`], in meters.
const WALL_HEIGHT_M: f32 = 0.1;
/// Height of the test kit's tee mat, above the start piece's origin: the felt, and the mat's 3 mm.
pub const TEE_M: f32 = 0.103;
/// Radius of the test kit's cup, in meters: a hole of the rules, 108 mm across, in the middle of its piece.
pub const CUP_RADIUS_M: f32 = 0.054;
/// Where the rail closing the test kit's end piece starts along Y, unturned: half a tile, less the rail's width.
pub const END_RAIL_Y_M: f32 = 0.42;

/// How fast the tests' ball falls, in meters per second squared.
pub fn gravity() -> f32 {
    settings().gravity_m_per_s2
}

/// The values of the tests' surface `name`.
pub fn values(name: &str) -> SurfaceValues {
    surfaces()
        .values(name)
        .unwrap_or_else(|| panic!("the tests list `{name}`"))
}

/// The tuning of the tests' ball on `world`.
pub fn tuning(world: &StaticWorld) -> BallTuning {
    BallTuning::new(settings(), &surfaces(), world)
}

/// The tuning of the tests' ball on `world`, its tick cut into `substeps`.
pub fn tuning_with_substeps(world: &StaticWorld, substeps: u32) -> BallTuning {
    let mut settings = settings();
    settings.substeps = NonZeroU32::new(substeps).expect("the tests' substeps are not zero");
    BallTuning::new(settings, &surfaces(), world)
}

/// A world of the meshes `meshes`, each at the origin, unturned.
fn world_of(meshes: &[CollisionMesh]) -> StaticWorld {
    let mut world = StaticWorld::new();
    world.bake(meshes.iter().map(|mesh| PlacedMesh {
        mesh,
        position: Vec3::ZERO,
        turn: Turn::new(0),
    }));
    world
}

/// A quad of `surface` with the corners `corners`, in order around it.
fn quad(surface: &str, corners: [Vec3; 4]) -> CollisionMesh {
    CollisionMesh::new(
        vec![surface.to_owned()],
        corners.to_vec(),
        vec![
            CollisionTriangle {
                corners: [0, 1, 2],
                surface: 0,
            },
            CollisionTriangle {
                corners: [0, 2, 3],
                surface: 0,
            },
        ],
    )
    .expect("the quad is valid")
}

/// A square floor of `surface` around the origin, rising by `rise` meters per meter along +X.
pub fn floor(surface: &str, rise: f32) -> CollisionMesh {
    let side = FLOOR_HALF_SIDE_M;
    let corner = |x: f32, y: f32| Vec3::new(x, y, rise * x);
    quad(
        surface,
        [
            corner(-side, -side),
            corner(side, -side),
            corner(side, side),
            corner(-side, side),
        ],
    )
}

/// A flat floor of `surface`, at height 0.
pub fn flat(surface: &str) -> StaticWorld {
    world_of(&[floor(surface, 0.0)])
}

/// A wall of `surface` standing on the floor at height 0, from `from` to `to`.
fn wall(surface: &str, from: Vec3, to: Vec3) -> CollisionMesh {
    let up = Vec3::new(0.0, 0.0, WALL_HEIGHT_M);
    quad(surface, [from, to, to + up, from + up])
}

/// A flat floor of `floor_surface`, at height 0, closed at [`WALL_X_M`] by a wall of `wall_surface` across X.
pub fn walled(floor_surface: &str, wall_surface: &str) -> StaticWorld {
    let side = FLOOR_HALF_SIDE_M;
    let wall = wall(
        wall_surface,
        Vec3::new(WALL_X_M, -side, 0.0),
        Vec3::new(WALL_X_M, side, 0.0),
    );
    world_of(&[floor(floor_surface, 0.0), wall])
}

/// A flat floor of `floor_surface`, at height 0, with a rail of `rail_surface` through the origin along the
/// level unit vector `along`: off the world's axes, when `along` is.
pub fn railed(floor_surface: &str, rail_surface: &str, along: Vec3) -> StaticWorld {
    let side = FLOOR_HALF_SIDE_M;
    let rail = wall(rail_surface, along * -side, along * side);
    world_of(&[floor(floor_surface, 0.0), rail])
}

/// A floor rising along +X.
pub struct Slope {
    pub world: StaticWorld,
    /// How many meters it rises per meter along X.
    pub rise: f32,
}

impl Slope {
    /// A floor of `surface` rising by `rise` meters per meter along +X, through the origin.
    pub fn new(surface: &str, rise: f32) -> Self {
        Self {
            world: world_of(&[floor(surface, rise)]),
            rise,
        }
    }

    /// The center of a ball resting on it above `(x, y)`.
    pub fn resting_at(&self, x: f32, y: f32) -> Vec3 {
        let normal = Vec3::new(-self.rise, 0.0, 1.0).normalize();
        Vec3::new(x, y, self.rise * x) + normal * BALL_RADIUS_M
    }
}

/// Where the shot of the test hole's determinism test comes to rest, bit for bit: stored from a run on Windows,
/// compared on every CI runner.
pub const HOLE_REST_BITS: [u32; 3] = [858_065_673, 1_084_086_069, 1_039_697_496];
