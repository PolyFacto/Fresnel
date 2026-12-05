//! Sprites: images drawn at a world position.

use fresnel_assets::{Handle, Image};
use fresnel_ecs::Component;
use fresnel_math::{IsoProjection, Vec2, WorldPos};

use crate::batch::SpriteInstance;

/// Offset from the corner of a tile to its centre, along `x` and along `y`, in tiles.
const TILE_CENTRE: f32 = 0.5;

/// The anchor of a new sprite: the centre of its image.
const CENTRE_ANCHOR: Vec2 = Vec2::splat(0.5);

/// Where a [`Sprite`] is placed in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Placement {
    /// On the isometric grid: the centre of the tile `(x, y)`, at the height `z`, all in whole
    /// tiles. Fits the ground, the walls and the objects laid out tile by tile.
    Grid {
        /// The tile along `x`.
        x: i32,
        /// The tile along `y`.
        y: i32,
        /// The height, in whole units.
        z: i32,
    },
    /// Anywhere in the world. Fits what moves, such as the characters.
    Free(WorldPos),
}

impl Placement {
    /// The centre of the tile `(x, y)` of the grid, at the height `z`.
    #[must_use]
    pub fn grid(x: i32, y: i32, z: i32) -> Self {
        Self::Grid { x, y, z }
    }

    /// The world position the sprite is drawn at.
    #[must_use]
    pub fn position(self) -> WorldPos {
        match self {
            Self::Grid { x, y, z } => {
                let [x, y, z] = [x, y, z].map(tile_to_f32);
                WorldPos::new(x + TILE_CENTRE, y + TILE_CENTRE, z)
            }
            Self::Free(position) => position,
        }
    }
}

/// A coordinate of a tile, in world units.
#[expect(
    clippy::cast_precision_loss,
    reason = "a world wider than 2^24 tiles, the integers `f32` holds exactly, is not drawn"
)]
fn tile_to_f32(tile: i32) -> f32 {
    tile as f32
}

impl From<WorldPos> for Placement {
    fn from(position: WorldPos) -> Self {
        Self::Free(position)
    }
}

/// An image drawn at a world position, through the isometric projection of the game.
///
/// The image is filtered, so it stays smooth at any scale of the screen. A sprite whose image is
/// not loaded yet, or failed to load, is not drawn. When the image is reloaded, the sprite is
/// drawn with the new version.
///
/// The placement is what is drawn: like the [`Camera`](crate::Camera), the sprite is part of the
/// presentation, written once per frame, and snapshots leave it out. The simulation keeps its
/// own position, which the game copies into the sprite.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sprite {
    /// The image drawn.
    pub image: Handle<Image>,
    /// Where the sprite is placed in the world.
    pub placement: Placement,
    /// The point of the image placed on the world position, as a fraction of its size: `(0.0,
    /// 0.0)` is its top left corner and `(1.0, 1.0)` its bottom right corner. The centre by
    /// default; the feet of a character are usually at the bottom centre, `(0.5, 1.0)`.
    pub anchor: Vec2,
    /// How many reference pixels one pixel of the image covers, greater than zero. `1.0` by
    /// default: the image is made for the reference resolution (see
    /// [`RenderConfig::reference_size`](crate::RenderConfig::reference_size)).
    pub scale: f32,
}

impl Component for Sprite {}

impl Sprite {
    /// A sprite of `image`, placed at `placement`, with its anchor at the centre of the image and
    /// a scale of `1.0`.
    ///
    /// The placement is a [`Placement`], or a [`WorldPos`] for a free position.
    #[must_use]
    pub fn new(image: Handle<Image>, placement: impl Into<Placement>) -> Self {
        Self {
            image,
            placement: placement.into(),
            anchor: CENTRE_ANCHOR,
            scale: 1.0,
        }
    }

    /// The same sprite, with its anchor at `anchor`, a fraction of the size of the image.
    #[must_use]
    pub fn with_anchor(self, anchor: Vec2) -> Self {
        Self { anchor, ..self }
    }

    /// The same sprite, with one pixel of its image covering `scale` reference pixels.
    #[must_use]
    pub fn with_scale(self, scale: f32) -> Self {
        Self { scale, ..self }
    }

    /// The depth of the sprite and the rectangle it covers on the screen, for an image of
    /// `image_size` pixels.
    pub(crate) fn layout(
        &self,
        projection: &IsoProjection,
        image_size: Vec2,
    ) -> (f32, SpriteInstance) {
        let position = self.placement.position();
        let size = image_size * self.scale;
        let origin = projection.to_screen(position).0 - self.anchor * size;
        (
            projection.depth(position),
            SpriteInstance {
                origin: origin.to_array(),
                size: size.to_array(),
                // Set to the rank of the sprite in the frame once the depths of all the sprites
                // of the frame are known.
                depth: 0.0,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn projection() -> IsoProjection {
        IsoProjection::new(Vec2::new(128.0, 64.0), 64.0)
    }

    fn handle() -> Handle<Image> {
        crate::test_support::image_handle()
    }

    #[test]
    fn grid_placement_is_the_centre_of_the_tile() {
        assert_eq!(
            Placement::grid(2, -1, 3).position(),
            WorldPos::new(2.5, -0.5, 3.0)
        );
        assert_eq!(
            Placement::grid(0, 0, 0).position(),
            WorldPos::new(0.5, 0.5, 0.0)
        );
    }

    #[test]
    fn free_placement_is_its_position() {
        let position = WorldPos::new(1.25, 3.5, 0.75);
        assert_eq!(Placement::from(position).position(), position);
    }

    #[test]
    fn anchor_is_placed_on_the_position() {
        let sprite = Sprite::new(handle(), WorldPos::new(1.0, 0.0, 0.0));
        let (_, instance) = sprite.layout(&projection(), Vec2::new(100.0, 40.0));
        // The world position projects to (64, 32); the centre of the image is placed there.
        assert_eq!(instance.origin, [14.0, 12.0]);
        assert_eq!(instance.size, [100.0, 40.0]);

        let feet = sprite.with_anchor(Vec2::new(0.5, 1.0));
        let (_, instance) = feet.layout(&projection(), Vec2::new(100.0, 40.0));
        assert_eq!(instance.origin, [14.0, -8.0]);
    }

    #[test]
    fn scale_multiplies_the_size_around_the_anchor() {
        let sprite = Sprite::new(handle(), WorldPos::ZERO).with_scale(0.5);
        let (_, instance) = sprite.layout(&projection(), Vec2::new(100.0, 40.0));
        assert_eq!(instance.size, [50.0, 20.0]);
        assert_eq!(instance.origin, [-25.0, -10.0]);
    }

    #[test]
    fn depth_follows_the_projection() {
        let projection = projection();
        let tile = Placement::grid(3, 4, 1);
        let (depth, _) = Sprite::new(handle(), tile).layout(&projection, Vec2::ONE);
        assert_eq!(depth, projection.depth(tile.position()));
    }
}
