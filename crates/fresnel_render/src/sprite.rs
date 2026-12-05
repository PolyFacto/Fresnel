//! Sprites: images drawn at a world position.

use fresnel_assets::{Handle, Image};
use fresnel_ecs::Component;
use fresnel_math::{IsoProjection, ScreenPos, Vec2, Vec3, WorldPos};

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

/// How a [`Sprite`] stands in the world, which sets the depth of each of its pixels.
///
/// Of two sprites on the same pixel, the one whose pixel has the greater depth is in front. The
/// depth of a pixel is computed from the world position of the sprite and its orientation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Orientation {
    /// Lying on the ground, such as a floor tile: each pixel has the depth of the point under it
    /// on the horizontal plane of the sprite, at the height of its world position. The lower a
    /// pixel on the screen, the closer it is to the camera.
    Flat,
    /// Standing, such as a character or a wall: the sprite is a plane facing the camera, and each
    /// pixel has the depth of the point at its height above the anchor. The higher a pixel on
    /// the screen, the closer it is to the camera; the pixels below the anchor are behind the
    /// floor under it, so the anchor of a character is the lowest point of its image. The
    /// default.
    #[default]
    Upright,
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
    /// How the sprite stands in the world, which sets the depth of each of its pixels.
    /// [`Orientation::Upright`] by default; a floor is [`Orientation::Flat`].
    pub orientation: Orientation,
}

impl Component for Sprite {}

impl Sprite {
    /// A sprite of `image`, placed at `placement`, with its anchor at the centre of the image, a
    /// scale of `1.0`, and upright.
    ///
    /// The placement is a [`Placement`], or a [`WorldPos`] for a free position.
    #[must_use]
    pub fn new(image: Handle<Image>, placement: impl Into<Placement>) -> Self {
        Self {
            image,
            placement: placement.into(),
            anchor: CENTRE_ANCHOR,
            scale: 1.0,
            orientation: Orientation::Upright,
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

    /// The same sprite, standing in the world as `orientation` says.
    #[must_use]
    pub fn with_orientation(self, orientation: Orientation) -> Self {
        Self {
            orientation,
            ..self
        }
    }

    /// The depth of the world position of the sprite, and the instance the shader draws it from,
    /// for an image of `image_size` pixels seen by a camera at `camera`.
    ///
    /// The depths of the instance are measured from the depth of the camera, which keeps the
    /// precision of an `f32` around it, wherever the camera is in the world.
    pub(crate) fn layout(
        &self,
        projection: &IsoProjection,
        camera: WorldPos,
        image_size: Vec2,
    ) -> (f32, SpriteInstance) {
        let position = self.placement.position();
        let size = image_size * self.scale;
        let anchor_px = self.anchor * size;
        let origin = projection.to_screen(position).0 - anchor_px;
        let slope = depth_slope(projection, self.orientation);
        let anchor_depth = projection.depth(WorldPos(position.0 - camera.0));
        (
            projection.depth(position),
            SpriteInstance {
                origin: origin.to_array(),
                size: size.to_array(),
                // The depth of the top edge of the image, the anchor being `anchor_px.y` lower.
                // Moved towards the camera to break the ties between sprites once the depths of
                // all the sprites of the frame are known.
                depth: [anchor_depth - slope * anchor_px.y, slope],
            },
        )
    }
}

/// How much the depth of the pixels of a sprite of `orientation` grows from one reference pixel
/// to the one below it on the screen, in tiles.
///
/// The depth of a pixel varies only along the height of the screen: along its width, a flat
/// sprite and an upright one both stay at the same distance from the camera.
fn depth_slope(projection: &IsoProjection, orientation: Orientation) -> f32 {
    match orientation {
        // The point of the ground under the pixel below, at any height.
        Orientation::Flat => {
            let below = projection.to_world(ScreenPos::new(0.0, 1.0), 0.0);
            projection.depth(below) - projection.depth(WorldPos::ZERO)
        }
        // One unit of height raises a point by `-to_screen(Z).y` pixels: the pixel below is that
        // much lower.
        Orientation::Upright => {
            let up = WorldPos(Vec3::Z);
            projection.depth(up) / projection.to_screen(up).0.y
        }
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

    /// The layout of `sprite` for an image of 100×40 pixels, through a camera at the origin.
    fn layout(sprite: Sprite) -> (f32, SpriteInstance) {
        sprite.layout(&projection(), WorldPos::ZERO, Vec2::new(100.0, 40.0))
    }

    /// The depth the instance gives to the pixels of the screen row `screen_y`.
    fn depth_at(instance: &SpriteInstance, screen_y: f32) -> f32 {
        let [top, slope] = instance.depth;
        top + slope * (screen_y - instance.origin[1])
    }

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 1e-5,
            "{actual} is not {expected}"
        );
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
        let (_, instance) = layout(sprite);
        // The world position projects to (64, 32); the centre of the image is placed there.
        assert_eq!(instance.origin, [14.0, 12.0]);
        assert_eq!(instance.size, [100.0, 40.0]);

        let feet = sprite.with_anchor(Vec2::new(0.5, 1.0));
        let (_, instance) = layout(feet);
        assert_eq!(instance.origin, [14.0, -8.0]);
    }

    #[test]
    fn scale_multiplies_the_size_around_the_anchor() {
        let sprite = Sprite::new(handle(), WorldPos::ZERO).with_scale(0.5);
        let (_, instance) = layout(sprite);
        assert_eq!(instance.size, [50.0, 20.0]);
        assert_eq!(instance.origin, [-25.0, -10.0]);
    }

    #[test]
    fn depth_follows_the_projection() {
        let projection = projection();
        let tile = Placement::grid(3, 4, 1);
        for orientation in [Orientation::Flat, Orientation::Upright] {
            let sprite = Sprite::new(handle(), tile).with_orientation(orientation);
            let (depth, _) = sprite.layout(&projection, WorldPos::ZERO, Vec2::ONE);
            assert_eq!(depth, projection.depth(tile.position()));
        }
    }

    #[test]
    fn sprites_are_upright_by_default() {
        let sprite = Sprite::new(handle(), WorldPos::ZERO);
        assert_eq!(sprite.orientation, Orientation::Upright);
        assert_eq!(Orientation::default(), Orientation::Upright);
        let flat = sprite.with_orientation(Orientation::Flat);
        assert_eq!(flat.orientation, Orientation::Flat);
    }

    #[test]
    fn pixels_of_a_flat_sprite_have_the_depth_of_the_ground_under_them() {
        let projection = projection();
        let position = WorldPos::new(2.25, -1.5, 0.75);
        let sprite = Sprite::new(handle(), position)
            .with_anchor(Vec2::new(0.25, 0.75))
            .with_orientation(Orientation::Flat);
        let (_, instance) = layout(sprite);
        let anchor = projection.to_screen(position).0;
        for screen in [
            anchor,
            Vec2::new(instance.origin[0], instance.origin[1]),
            anchor + Vec2::new(-30.0, 10.0),
            anchor + Vec2::new(40.0, -25.0),
        ] {
            // The point of the plane of the sprite, at its height, under the pixel.
            let ground = projection.to_world(ScreenPos(screen), position.0.z);
            assert_close(depth_at(&instance, screen.y), projection.depth(ground));
        }
        // Lower on the screen is closer to the camera.
        assert!(instance.depth[1] > 0.0);
    }

    #[test]
    fn pixels_of_an_upright_sprite_have_the_depth_of_their_height_above_the_anchor() {
        let projection = projection();
        let position = WorldPos::new(-1.0, 3.5, 0.5);
        let sprite = Sprite::new(handle(), position).with_anchor(Vec2::new(0.5, 1.0));
        let (_, instance) = layout(sprite);
        let anchor = projection.to_screen(position).0;
        // One unit of height is 64 pixels higher on the screen.
        for height in [0.0, 0.25, 0.5, -0.125] {
            let raised = WorldPos(position.0 + Vec3::Z * height);
            let screen_y = anchor.y - height * 64.0;
            assert_close(depth_at(&instance, screen_y), projection.depth(raised));
        }
        // Higher on the screen is closer to the camera.
        assert!(instance.depth[1] < 0.0);
    }

    #[test]
    fn upright_sprite_meets_the_floor_on_the_row_of_its_anchor() {
        let projection = projection();
        let position = WorldPos::new(1.5, 2.25, 0.0);
        let anchor_y = projection.to_screen(position).0.y;
        let (_, standing) =
            layout(Sprite::new(handle(), position).with_anchor(Vec2::new(0.5, 1.0)));
        let (_, floor) = layout(
            Sprite::new(handle(), Placement::grid(1, 2, 0)).with_orientation(Orientation::Flat),
        );
        assert_close(depth_at(&standing, anchor_y), depth_at(&floor, anchor_y));
        // Above the anchor, the upright sprite is in front of the floor.
        assert!(depth_at(&standing, anchor_y - 1.0) > depth_at(&floor, anchor_y - 1.0));
    }

    #[test]
    fn depths_of_the_instance_are_measured_from_the_camera() {
        let projection = projection();
        let position = WorldPos::new(1.0, 2.0, 0.5);
        let camera = WorldPos::new(-3.0, 4.0, 1.0);
        let sprite = Sprite::new(handle(), position).with_anchor(Vec2::new(0.5, 1.0));
        let (_, instance) = sprite.layout(&projection, camera, Vec2::new(100.0, 40.0));
        let anchor_y = projection.to_screen(position).0.y;
        assert_close(
            depth_at(&instance, anchor_y),
            projection.depth(position) - projection.depth(camera),
        );
    }
}
