//! The mini golf test kit (`fresnel_tools test-kit`, `crates/fresnel_tools/blender/test_kit.py`): its pieces'
//! collision as Blender exported it, in `tests/kit`, and courses assembled from them.
//!
//! The files are the output of `fresnel_tools render` for each piece: built again with the commands of the
//! mini golf kit demo (`crates/fresnel_platform/examples/minigolf_kit/main.rs`), then copied from
//! `target/minigolf_kit/content/sprites/<piece>/collision.fcol` to `tests/kit/<piece>.fcol`.

use fresnel_app::Turn;
use fresnel_assets::CollisionMesh;
use fresnel_core::math::Vec3;
use fresnel_physics::{PlacedMesh, StaticWorld};

/// A ball of the rules: 42.7 mm across.
pub const BALL_RADIUS_M: f32 = 0.021_35;
/// Height of the felt of a flat piece, above its origin.
pub const FELT_M: f32 = 0.1;

/// A piece of the kit: a tile of 1 m, its lane running along Y between rails, the ball coming in from -Y.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    Straight,
    /// A straight lane with a tee mat.
    Start,
    /// A lane closed by a rail at +Y.
    End,
    /// In from -Y, out to +X.
    Turn,
    /// Rising from -Y to +Y.
    Slope,
    /// A kicker across the lane.
    Ramp,
    /// The cup, in the middle.
    Cup,
    /// A post in the middle.
    Post,
}

impl Piece {
    pub const ALL: [Self; 8] = [
        Self::Straight,
        Self::Start,
        Self::End,
        Self::Turn,
        Self::Slope,
        Self::Ramp,
        Self::Cup,
        Self::Post,
    ];

    fn file_name(self) -> &'static str {
        match self {
            Self::Straight => "straight",
            Self::Start => "start",
            Self::End => "end",
            Self::Turn => "turn",
            Self::Slope => "slope",
            Self::Ramp => "ramp",
            Self::Cup => "cup",
            Self::Post => "post",
        }
    }
}

/// Every piece's collision, loaded.
pub struct Kit {
    meshes: Vec<CollisionMesh>,
}

impl Kit {
    pub fn load() -> Self {
        let meshes = Piece::ALL
            .iter()
            .map(|piece| {
                let path = format!(
                    "{}/tests/kit/{}.fcol",
                    env!("CARGO_MANIFEST_DIR"),
                    piece.file_name()
                );
                let bytes = std::fs::read(&path).expect("the kit's files are in the repository");
                CollisionMesh::decode(&bytes).expect("the kit's files are valid")
            })
            .collect();
        Self { meshes }
    }

    pub fn mesh(&self, piece: Piece) -> &CollisionMesh {
        let index = Piece::ALL
            .iter()
            .position(|&known| known == piece)
            .expect("every piece is in the kit");
        &self.meshes[index]
    }

    /// A world of `layout`: each piece at its tile's center, turned.
    pub fn world(&self, layout: &[(Piece, Vec3, Turn)]) -> StaticWorld {
        let mut world = StaticWorld::new();
        world.bake(layout.iter().map(|&(piece, position, turn)| PlacedMesh {
            mesh: self.mesh(piece),
            position,
            turn,
        }));
        world
    }
}

/// A hole of the kit's pieces: from the tee, north over a hump and a jump, then east past a post, to the cup.
pub fn hole() -> Vec<(Piece, Vec3, Turn)> {
    [
        (Piece::End, (0, -1), 2),
        (Piece::Start, (0, 0), 0),
        (Piece::Straight, (0, 1), 0),
        (Piece::Slope, (0, 2), 0),
        (Piece::Slope, (0, 3), 2),
        (Piece::Ramp, (0, 4), 0),
        (Piece::Turn, (0, 5), 0),
        (Piece::Post, (1, 5), 1),
        (Piece::Cup, (2, 5), 1),
        (Piece::End, (3, 5), 3),
    ]
    .map(|(piece, tile, turns)| (piece, tile_center(tile), Turn::new(turns)))
    .to_vec()
}

/// The center of the tile at `(column, row)`, on the ground.
pub fn tile_center((column, row): (i32, i32)) -> Vec3 {
    Vec3::new(column as f32, row as f32, 0.0)
}
