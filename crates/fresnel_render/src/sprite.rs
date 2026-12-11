//! Sprites: images of the world, facing the camera.

use fresnel_assets::Handle;
use fresnel_core::math::Vec2;
use fresnel_ecs::Component;
use serde::{Deserialize, Serialize};

use crate::color::Color;
use crate::texture::Texture;

/// An image drawn in the world, facing the camera, at the entity's [`Position`](fresnel_app::Position): a
/// component of the presentation. Entities without a `Position` are not drawn.
///
/// The image is a region of a texture, drawn `size` meters wide (across the screen) and high (up the screen),
/// whatever the camera's angle. It is opaque where its image covers more than half a pixel (alpha above one half)
/// and shows nothing elsewhere, flat at its anchor's depth along the view: nearer sprites cover farther ones,
/// whatever the order they are drawn in. Its material is the default one: facing the camera, matte, not
/// metallic, and glowing only if given an [`emission_nits`](Self::emission_nits). It is drawn between two ticks at the position interpolated from the previous tick to
/// the current one: its motion is smooth at any frame rate.
///
/// ```
/// use fresnel_app::Position;
/// use fresnel_core::math::{Vec2, Vec3};
/// use fresnel_ecs::World;
/// use fresnel_assets::Assets;
/// use fresnel_render::{Sprite, Texture};
///
/// let mut world = World::new();
/// let mut textures = Assets::<Texture>::new();
/// let crate_texture = textures.add(Texture::from_fn(32, 32, |_, _| [150, 100, 50, 255])?);
/// world.insert_resource(textures);
/// // A one-meter crate standing at (2, 3) on the ground.
/// world.spawn((Position::new(Vec3::new(2.0, 3.0, 0.0)), Sprite::new(crate_texture, Vec2::ONE)));
/// # Ok::<(), fresnel_render::Error>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sprite {
    /// The texture the image is cut from. While it loads, the sprite is not drawn; if it failed to load, the
    /// sprite shows a magenta and black checkerboard.
    pub texture: Handle<Texture>,
    /// The part of the texture drawn.
    pub region: TextureRegion,
    /// Width and height of the image in the world, in meters.
    pub size: Vec2,
    /// The point of the image that stands at the entity's position, as fractions of its width and height from
    /// its bottom-left corner: (0.5, 0) is the middle of its bottom edge (a character's feet), (0.5, 0.5) its
    /// center.
    pub anchor: Vec2,
    /// Multiplies the image's colors, each component from 0 to 1 (beyond, clamped); [`Color::WHITE`] leaves them
    /// as they are.
    pub tint: Color,
    /// How bright the image glows, in candelas per square meter (ADR 0043): it emits its colors, tinted, as
    /// bright as this where they are white. Zero, the default, for an image that only reflects the light; a
    /// marker that must read in the dark (an aim, a pickup) glows. Emission lights nothing around it.
    pub emission_nits: f32,
}

impl Component for Sprite {}

impl Sprite {
    /// The anchor at the middle of the image's bottom edge: where a character's feet touch the ground.
    pub const BOTTOM_CENTER: Vec2 = Vec2::new(0.5, 0.0);

    /// The whole of `texture`, `size` meters wide and high, standing on its [`BOTTOM_CENTER`](Self::BOTTOM_CENTER),
    /// untinted, not glowing.
    #[must_use]
    pub fn new(texture: Handle<Texture>, size: Vec2) -> Self {
        Self {
            texture,
            region: TextureRegion::WHOLE,
            size,
            anchor: Self::BOTTOM_CENTER,
            tint: Color::WHITE,
            emission_nits: 0.0,
        }
    }
}

/// A rectangle of a texture, as fractions of its width and height from its top-left corner: (0, 0) is the
/// top-left corner, (1, 1) the bottom-right one. Scene files write it `(min: (0.0, 0.0), max: (0.5, 1.0))`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextureRegion {
    /// The top-left corner.
    pub min: Vec2,
    /// The bottom-right corner.
    pub max: Vec2,
}

impl TextureRegion {
    /// The whole texture.
    pub const WHOLE: Self = Self {
        min: Vec2::ZERO,
        max: Vec2::ONE,
    };
}
