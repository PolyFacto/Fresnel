//! Sprites: images drawn at a world position.

use fresnel_assets::{DepthMap, Handle, Image};
use fresnel_ecs::{Component, SerialiseMode};
use fresnel_math::{IsoProjection, ScreenPos, Vec2, Vec3, WorldPos};
use serde::{Deserialize, Serialize};

use crate::batch::SpriteInstance;
use crate::view::size_to_vec2;

/// Offset from the corner of a tile to its centre, along `x` and along `y`, in tiles.
const TILE_CENTRE: f32 = 0.5;

/// The anchor of a new sprite: the centre of its image.
const CENTRE_ANCHOR: Vec2 = Vec2::splat(0.5);

/// The scale of a new sprite: one pixel of its image covers one reference pixel.
const DEFAULT_SCALE: f32 = 1.0;

/// The placement of a sprite read without one: the origin of the world.
const DEFAULT_PLACEMENT: Placement = Placement::Free(WorldPos::ZERO);

/// Where a [`Sprite`] is placed in the world.
///
/// In a scene, it is written `Grid(x: 2, y: 3, z: 0)` or `Free((2.5, 3.0, 0.0))`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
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

/// A rectangle of the pixels of an image, which a [`Sprite`] draws instead of the whole image.
///
/// Its position is the one of its top left pixel, from the top left corner of the image, and its
/// size is in pixels too. The frames of an animation are regions of one sprite sheet.
///
/// In a scene, it is written `(x: 0, y: 64, width: 32, height: 64)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Region {
    /// The column of the left edge of the region, in pixels.
    pub x: u32,
    /// The row of the top edge of the region, in pixels.
    pub y: u32,
    /// The width of the region, in pixels.
    pub width: u32,
    /// The height of the region, in pixels.
    pub height: u32,
}

impl Region {
    /// The region of `width` by `height` pixels whose top left pixel is `(x, y)`.
    #[must_use]
    pub fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Whether the region holds at least one pixel and lies inside an image of `image_size`
    /// pixels.
    #[must_use]
    pub fn fits(self, image_size: (u32, u32)) -> bool {
        let fits_in = |start: u32, length: u32, image: u32| {
            length > 0 && start.checked_add(length).is_some_and(|end| end <= image)
        };
        fits_in(self.x, self.width, image_size.0) && fits_in(self.y, self.height, image_size.1)
    }
}

/// How a [`Sprite`] stands in the world, which sets the depth of each of its pixels.
///
/// Of two sprites on the same pixel, the one whose pixel has the greater depth is in front. The
/// depth of a pixel is computed from the world position of the sprite and its orientation.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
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

impl Orientation {
    /// How much the depth of the pixels of a sprite of this orientation grows from one reference
    /// pixel to the one below it on the screen, in tiles, through `projection`.
    ///
    /// The depth of a pixel varies only along the height of the screen: along its width, a flat
    /// sprite and an upright one both stay at the same distance from the camera. The pixel whose
    /// centre is `dy` reference pixels below the anchor of a sprite of scale `1.0` has the depth
    /// of the world position of the sprite, [`IsoProjection::depth`], plus `dy` times the slope.
    /// A tool that renders the [`DepthMap`] of a model stores, for each pixel, the depth of the
    /// point of the model under it minus that depth.
    #[must_use]
    pub fn depth_slope(self, projection: &IsoProjection) -> f32 {
        match self {
            // The point of the ground under the pixel below, at any height.
            Self::Flat => {
                let below = projection.to_world(ScreenPos::new(0.0, 1.0), 0.0);
                projection.depth(below) - projection.depth(WorldPos::ZERO)
            }
            // One unit of height raises a point by `-to_screen(Z).y` pixels: the pixel below is
            // that much lower.
            Self::Upright => {
                let up = WorldPos(Vec3::Z);
                projection.depth(up) / projection.to_screen(up).0.y
            }
        }
    }
}

/// An image drawn at a world position, through the isometric projection of the game.
///
/// The image is filtered, so it stays smooth at any scale of the screen. A sprite whose image is
/// not loaded yet, or failed to load, is not drawn. When the image is reloaded, the sprite is
/// drawn with the new version.
///
/// A sprite draws the whole image, or only a [`Region`] of it, such as a frame of a sprite sheet.
/// The filtering never reads the pixels around the region, so the frames next to it do not
/// bleed into it.
///
/// A sprite can have a [`DepthMap`], of the size of its image, which adds its own depth to each
/// pixel, on top of the depth its position and its [`Orientation`] give it: a wall several tiles
/// long, diagonal on the screen, then hides what is behind it along its whole length (see
/// [`DEPTH_MAP_ZERO`](crate::DEPTH_MAP_ZERO) for its encoding). A sprite whose depth map is not
/// loaded yet, or failed to load, is not drawn, nor is one whose depth map is not the size of its
/// image.
///
/// A sprite is a material, lit by the metallic-roughness PBR model: by the
/// [`AmbientLight`](crate::AmbientLight) of the world, which its metallic and smooth pixels
/// reflect. It can have a normal map, which gives the direction each of its pixels faces, and an
/// ORM map, which gives their ambient occlusion, roughness and metallic, both images of the size
/// of its image, read at the same place (see [`normal_map_texel`](crate::normal_map_texel) and
/// [`DEFAULT_ORM`](crate::DEFAULT_ORM) for their encodings). Without a normal map, a flat sprite
/// faces up the world and an upright one faces the camera; without an ORM map, a sprite is rough
/// and not metallic, without ambient occlusion. A sprite whose maps are not loaded yet, failed to
/// load, or are not the size of its image is not drawn.
///
/// The placement is what is drawn: like the [`Camera`](crate::Camera), the sprite is part of the
/// presentation, written once per frame, and snapshots leave it out. The simulation keeps its
/// own position, the [`Position`](fresnel_spatial::Position), which the engine copies into the
/// sprite.
///
/// In a world that holds a [`SpatialIndex`](fresnel_spatial::SpatialIndex), the renderer finds
/// the sprites in view through it: a sprite is drawn only when its entity has a `Position`.
///
/// The formats of the ECS hold it under the name `sprite`, its image as the path of its asset
/// (see [`Assets::writing`](fresnel_assets::Assets::writing)). In a scene, only the image is
/// needed: the other fields left out take the values [`Sprite::new`] gives them, and the
/// placement is the origin of the world, until the engine copies the `Position` into it.
///
/// ```ron
/// "sprite": (
///     image: "images/wall.png",
///     depth_map: Some("images/wall_depth.png"),
///     normal_map: Some("images/wall_normal.png"),
///     orm_map: Some("images/wall_orm.png"),
///     anchor: (0.5, 0.9),
/// ),
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sprite {
    /// The image drawn.
    pub image: Handle<Image>,
    /// The depth map of the image, of the same size, or `None`, by default, for none: the depth
    /// of each pixel is then the one its position and its orientation give it. It follows the
    /// region of the image drawn.
    #[serde(default)]
    pub depth_map: Option<Handle<DepthMap>>,
    /// The normal map of the image, of the same size, or `None`, by default, for none: each pixel
    /// then faces the direction its orientation gives it. It follows the region of the image
    /// drawn.
    #[serde(default)]
    pub normal_map: Option<Handle<Image>>,
    /// The ORM map of the image, of the same size, or `None`, by default, for none: each pixel is
    /// then rough and not metallic, without ambient occlusion. It follows the region of the image
    /// drawn.
    #[serde(default)]
    pub orm_map: Option<Handle<Image>>,
    /// The part of the image drawn, or `None`, by default, for the whole image. A region that is
    /// empty or does not lie inside the image is not drawn, and the error is logged.
    #[serde(default)]
    pub region: Option<Region>,
    /// Where the sprite is placed in the world.
    #[serde(default = "default_placement")]
    pub placement: Placement,
    /// The point of the image placed on the world position, as a fraction of its size, or of the
    /// size of the region drawn: `(0.0, 0.0)` is its top left corner and `(1.0, 1.0)` its bottom
    /// right corner. The centre by default; the feet of a character are usually at the bottom
    /// centre, `(0.5, 1.0)`.
    #[serde(default = "default_anchor")]
    pub anchor: Vec2,
    /// How many reference pixels one pixel of the image covers, greater than zero. `1.0` by
    /// default: the image is made for the reference resolution (see
    /// [`RenderConfig::reference_size`](crate::RenderConfig::reference_size)).
    #[serde(default = "default_scale")]
    pub scale: f32,
    /// How the sprite stands in the world, which sets the depth of each of its pixels.
    /// [`Orientation::Upright`] by default; a floor is [`Orientation::Flat`].
    #[serde(default)]
    pub orientation: Orientation,
}

impl Component for Sprite {
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("sprite");
}

fn default_placement() -> Placement {
    DEFAULT_PLACEMENT
}

fn default_anchor() -> Vec2 {
    CENTRE_ANCHOR
}

fn default_scale() -> f32 {
    DEFAULT_SCALE
}

impl Sprite {
    /// A sprite of the whole `image`, placed at `placement`, with its anchor at the centre of the
    /// image, a scale of `1.0`, upright, and without a depth map, a normal map nor an ORM map.
    ///
    /// The placement is a [`Placement`], or a [`WorldPos`] for a free position.
    #[must_use]
    pub fn new(image: Handle<Image>, placement: impl Into<Placement>) -> Self {
        Self {
            image,
            depth_map: None,
            normal_map: None,
            orm_map: None,
            region: None,
            placement: placement.into(),
            anchor: CENTRE_ANCHOR,
            scale: DEFAULT_SCALE,
            orientation: Orientation::Upright,
        }
    }

    /// The same sprite, adding the depths of `depth_map`, of the size of its image, to its
    /// pixels.
    #[must_use]
    pub fn with_depth_map(self, depth_map: Handle<DepthMap>) -> Self {
        Self {
            depth_map: Some(depth_map),
            ..self
        }
    }

    /// The same sprite, facing the directions of `normal_map`, of the size of its image.
    #[must_use]
    pub fn with_normal_map(self, normal_map: Handle<Image>) -> Self {
        Self {
            normal_map: Some(normal_map),
            ..self
        }
    }

    /// The same sprite, made of the material of `orm_map`, of the size of its image.
    #[must_use]
    pub fn with_orm_map(self, orm_map: Handle<Image>) -> Self {
        Self {
            orm_map: Some(orm_map),
            ..self
        }
    }

    /// The same sprite, drawing only the `region` of its image.
    #[must_use]
    pub fn with_region(self, region: Region) -> Self {
        Self {
            region: Some(region),
            ..self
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
    /// Returns `None` when the region of the sprite does not fit in the image (see
    /// [`Region::fits`]).
    ///
    /// The depths of the instance are measured from the depth of the camera, which keeps the
    /// precision of an `f32` around it, wherever the camera is in the world.
    pub(crate) fn layout(
        &self,
        projection: &IsoProjection,
        camera: WorldPos,
        image_size: (u32, u32),
    ) -> Option<(f32, SpriteInstance)> {
        let image_size_px = size_to_vec2(image_size);
        let (region_origin, region_size) = match self.region {
            None => (Vec2::ZERO, image_size_px),
            Some(region) if region.fits(image_size) => (
                size_to_vec2((region.x, region.y)),
                size_to_vec2((region.width, region.height)),
            ),
            Some(_) => return None,
        };
        let position = self.placement.position();
        let size = region_size * self.scale;
        let anchor_px = self.anchor * size;
        let origin = projection.to_screen(position).0 - anchor_px;
        let slope = self.orientation.depth_slope(projection);
        let anchor_depth = projection.depth(WorldPos(position.0 - camera.0));
        let uv_min = region_origin / image_size_px;
        let uv_max = (region_origin + region_size) / image_size_px;
        Some((
            projection.depth(position),
            SpriteInstance {
                origin: origin.to_array(),
                size: size.to_array(),
                // The depth of the top edge of the image, the anchor being `anchor_px.y` lower.
                // Moved towards the camera to break the ties between sprites once the depths of
                // all the sprites of the frame are known.
                depth: [anchor_depth - slope * anchor_px.y, slope],
                uv: [uv_min.x, uv_min.y, uv_max.x, uv_max.y],
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use fresnel_ecs::{TypeRegistry, World};

    use super::*;
    use crate::test_support::TestAssets;

    fn projection() -> IsoProjection {
        IsoProjection::new(Vec2::new(128.0, 64.0), 64.0)
    }

    fn handle() -> Handle<Image> {
        crate::test_support::image_handle()
    }

    /// The layout of `sprite` for an image of 100×40 pixels, through a camera at the origin.
    fn layout(sprite: Sprite) -> (f32, SpriteInstance) {
        sprite
            .layout(&projection(), WorldPos::ZERO, (100, 40))
            .unwrap()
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
            let (depth, _) = sprite.layout(&projection, WorldPos::ZERO, (1, 1)).unwrap();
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
        let (_, instance) = sprite.layout(&projection, camera, (100, 40)).unwrap();
        let anchor_y = projection.to_screen(position).0.y;
        assert_close(
            depth_at(&instance, anchor_y),
            projection.depth(position) - projection.depth(camera),
        );
    }

    #[test]
    fn whole_image_covers_all_of_its_texture() {
        let (_, instance) = layout(Sprite::new(handle(), WorldPos::ZERO));
        assert_eq!(instance.uv, [0.0, 0.0, 1.0, 1.0]);
    }

    #[test]
    fn region_sets_the_size_and_the_texture_coordinates() {
        // The second of 4 frames of 25×40 pixels, in a row.
        let sprite = Sprite::new(handle(), WorldPos::ZERO).with_region(Region::new(25, 0, 25, 40));
        let (_, instance) = layout(sprite);
        assert_eq!(instance.size, [25.0, 40.0]);
        assert_eq!(instance.origin, [-12.5, -20.0]);
        assert_eq!(instance.uv, [0.25, 0.0, 0.5, 1.0]);

        let scaled = sprite.with_scale(2.0);
        let (_, instance) = layout(scaled);
        assert_eq!(instance.size, [50.0, 80.0]);
        assert_eq!(instance.uv, [0.25, 0.0, 0.5, 1.0]);
    }

    #[test]
    fn anchor_is_a_fraction_of_the_region() {
        let sprite = Sprite::new(handle(), WorldPos::new(1.0, 0.0, 0.0))
            .with_region(Region::new(50, 10, 20, 30))
            .with_anchor(Vec2::new(0.5, 1.0));
        let (_, instance) = layout(sprite);
        // The world position projects to (64, 32): the bottom centre of the region is there.
        assert_eq!(instance.origin, [54.0, 2.0]);
    }

    #[test]
    fn region_out_of_the_image_is_not_drawn() {
        let sprite = Sprite::new(handle(), WorldPos::ZERO);
        let projection = projection();
        for region in [
            Region::new(0, 0, 0, 40),
            Region::new(0, 0, 100, 0),
            Region::new(90, 0, 11, 40),
            Region::new(0, 1, 100, 40),
            Region::new(u32::MAX, 0, 2, 40),
        ] {
            assert!(!region.fits((100, 40)), "{region:?}");
            let layout = sprite
                .with_region(region)
                .layout(&projection, WorldPos::ZERO, (100, 40));
            assert!(layout.is_none(), "{region:?}");
        }
        assert!(Region::new(0, 0, 100, 40).fits((100, 40)));
        assert!(Region::new(99, 39, 1, 1).fits((100, 40)));
    }

    #[test]
    fn sprites_draw_the_whole_image_by_default() {
        assert_eq!(Sprite::new(handle(), WorldPos::ZERO).region, None);
    }

    #[test]
    fn sprites_have_no_normal_map_nor_orm_map_by_default() {
        let sprite = Sprite::new(handle(), WorldPos::ZERO);
        assert_eq!(sprite.normal_map, None);
        assert_eq!(sprite.orm_map, None);
        let mut assets = TestAssets::new();
        let normal = assets.assets.load::<Image>("wall_normal.png");
        let orm = assets.assets.load::<Image>("wall_orm.png");
        let lit = sprite.with_normal_map(normal).with_orm_map(orm);
        assert_eq!((lit.normal_map, lit.orm_map), (Some(normal), Some(orm)));
    }

    #[test]
    fn sprites_have_no_depth_map_by_default() {
        let sprite = Sprite::new(handle(), WorldPos::ZERO);
        assert_eq!(sprite.depth_map, None);
        let map = TestAssets::new().assets.load::<DepthMap>("wall_depth.png");
        assert_eq!(sprite.with_depth_map(map).depth_map, Some(map));
    }

    fn sprite_types() -> TypeRegistry {
        let mut types = TypeRegistry::new();
        types.register_component::<Sprite>();
        types
    }

    /// The sprite of the only entity of `world`.
    fn only_sprite(world: &mut World) -> Sprite {
        let sprites: Vec<Sprite> = world.query::<&Sprite>().copied().collect();
        let [sprite] = sprites[..] else {
            panic!("one sprite is read, not {}", sprites.len());
        };
        sprite
    }

    #[test]
    fn sprites_go_through_both_formats() {
        let mut assets = TestAssets::new();
        let image = assets.assets.load::<Image>("sheets/hero.png");
        let depth_map = assets.assets.load::<DepthMap>("sheets/hero_depth.png");
        let normal_map = assets.assets.load::<Image>("sheets/hero_normal.png");
        let orm_map = assets.assets.load::<Image>("sheets/hero_orm.png");
        let sprites = [
            Sprite::new(image, Placement::grid(2, -1, 3))
                .with_depth_map(depth_map)
                .with_normal_map(normal_map)
                .with_orm_map(orm_map)
                .with_region(Region::new(32, 64, 32, 64))
                .with_anchor(Vec2::new(0.5, 1.0))
                .with_scale(2.0)
                .with_orientation(Orientation::Flat),
            Sprite::new(image, WorldPos::new(1.5, 2.0, 0.5)),
        ];
        for sprite in sprites {
            let mut world = World::new();
            world.spawn(sprite);

            let text = assets.assets.writing(|| world.to_text()).unwrap();
            assert!(text.contains(r#""sprite": ("#), "{text}");
            assert!(text.contains(r#"image: "sheets/hero.png""#), "{text}");
            if sprite.depth_map.is_some() {
                for map in [
                    r#"depth_map: Some("sheets/hero_depth.png")"#,
                    r#"normal_map: Some("sheets/hero_normal.png")"#,
                    r#"orm_map: Some("sheets/hero_orm.png")"#,
                ] {
                    assert!(text.contains(map), "{text}");
                }
            }
            let mut copy = World::new();
            assets
                .assets
                .reading(|| copy.read_text(&text, &sprite_types()))
                .unwrap();
            assert_eq!(only_sprite(&mut copy), sprite, "{text}");

            let bytes = assets.assets.writing(|| world.to_binary()).unwrap();
            let mut copy = World::new();
            assets
                .assets
                .reading(|| copy.read_binary(&bytes, &sprite_types()))
                .unwrap();
            assert_eq!(only_sprite(&mut copy), sprite);
        }
    }

    #[test]
    fn a_sprite_read_with_only_its_image_takes_the_defaults() {
        let mut assets = TestAssets::new();
        let text = r#"(entities: { 0: { "sprite": (image: "wall.png") } })"#;
        let mut world = World::new();
        assets
            .assets
            .reading(|| world.read_text(text, &sprite_types()))
            .unwrap();

        let image = assets.assets.load::<Image>("wall.png");
        assert_eq!(
            only_sprite(&mut world),
            Sprite::new(image, WorldPos::ZERO),
            "the image read is loaded, and the placement is the origin"
        );
    }
}
