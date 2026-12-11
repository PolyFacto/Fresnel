//! What the frame draws of a sprite, plain or a frame of a packed one, and the material its batch binds.

use fresnel_assets::Handle;
use fresnel_core::math::Vec2;

use crate::color::Color;
use crate::sprite::{Sprite, TextureRegion};
use crate::sprite_sheet::SpritePage;
use crate::texture::Texture;

/// What a batch of sprites is drawn with: the textures it binds, and the shader that reads them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpriteMaterial {
    /// A [`Sprite`]'s texture as the base color, and the default material for the rest.
    Plain(Handle<Texture>),
    /// Every layer of an atlas page of packed sprites.
    Packed(SpritePage),
}

impl SpriteMaterial {
    /// The kind of [`Plain`](Self::Plain) materials in [`key`](Self::key).
    const PLAIN: u32 = 0;
    /// The kind of [`Packed`](Self::Packed) materials in [`key`](Self::key).
    const PACKED: u32 = 1;

    /// The material as two numbers, its kind and the index of its texture or page: sorted, they group a kind's
    /// materials together, so that the pipeline changes once.
    pub(crate) fn key(self) -> (u32, u32) {
        match self {
            Self::Plain(texture) => (Self::PLAIN, texture.index()),
            Self::Packed(page) => (Self::PACKED, page.index()),
        }
    }

    /// The material of a [`key`](Self::key).
    pub(crate) fn from_key((kind, index): (u32, u32)) -> Self {
        if kind == Self::PLAIN {
            Self::Plain(Handle::from_index(index))
        } else {
            Self::Packed(SpritePage::from_index(index))
        }
    }
}

/// A sprite as the frame draws it, before its position is known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DrawnSprite {
    pub(crate) material: SpriteMaterial,
    /// The part of the material's textures drawn.
    pub(crate) region: TextureRegion,
    /// Width and height in the world, meters.
    pub(crate) size: Vec2,
    /// The point of the image at the entity's position, fractions of the size from its bottom-left corner.
    pub(crate) anchor: Vec2,
    pub(crate) tint: Color,
    /// Meters along the view from the anchor's depth that the depth layer's 0 and 1 stand for. Plain sprites
    /// have none: zero, flat at their anchor's depth.
    pub(crate) depth_range_m: Vec2,
    /// Luminance of the emission layer's white, candelas per square meter. Plain sprites emit their image's
    /// colors.
    pub(crate) emission_nits: f32,
}

impl From<&Sprite> for DrawnSprite {
    fn from(sprite: &Sprite) -> Self {
        Self {
            material: SpriteMaterial::Plain(sprite.texture),
            region: sprite.region,
            size: sprite.size,
            anchor: sprite.anchor,
            tint: sprite.tint,
            depth_range_m: Vec2::ZERO,
            emission_nits: sprite.emission_nits,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn materials_survive_their_key_and_plain_ones_sort_first() {
        let plain = SpriteMaterial::Plain(Handle::from_index(7));
        let packed = SpriteMaterial::Packed(SpritePage::from_index(2));
        for material in [plain, packed] {
            assert_eq!(SpriteMaterial::from_key(material.key()), material);
        }
        assert!(plain.key() < packed.key());
    }

    #[test]
    fn plain_sprites_are_flat() {
        let sprite = Sprite::new(Handle::from_index(3), Vec2::ONE);
        let drawn = DrawnSprite::from(&sprite);
        assert_eq!(drawn.material, SpriteMaterial::Plain(sprite.texture));
        assert_eq!(drawn.depth_range_m, Vec2::ZERO);
    }
}
