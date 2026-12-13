//! Entities the player must always see: where what stands in front hides their sprite, it shows through as a
//! silhouette of its own color (ADR 0076).

use fresnel_ecs::Component;

use crate::color::Color;

/// Shows the entity's sprite ([`Sprite`](crate::Sprite) or [`AnimatedSprite`](crate::AnimatedSprite)) through
/// whatever hides it: where a sprite in front covers it (a tree, a lantern post, a rail), its hidden part is drawn over
/// the frame as a silhouette of [`color`](Self::color), outlined, unlit; where nothing hides it, nothing changes.
///
/// For what the player follows or plays (the ball, a character), not for scenery: each costs a little every frame.
///
/// ```
/// use fresnel_app::Position;
/// use fresnel_assets::Handle;
/// use fresnel_core::math::{Vec2, Vec3};
/// use fresnel_ecs::World;
/// use fresnel_render::{Color, ShowsThrough, Sprite};
///
/// let mut world = World::new();
/// let disc = Handle::from_index(0);
/// // A ball: a warm white silhouette where a tree hides it.
/// world.spawn((
///     Position::new(Vec3::ZERO),
///     Sprite::new(disc, Vec2::splat(0.1)),
///     ShowsThrough::new(Color::new(1.0, 0.9, 0.7)),
/// ));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShowsThrough {
    /// The silhouette's color, linear, from 0 to 1: shown as it is, neither lit nor exposed.
    pub color: Color,
}

impl Component for ShowsThrough {}

impl ShowsThrough {
    /// Showing through in `color`.
    #[must_use]
    pub const fn new(color: Color) -> Self {
        Self { color }
    }

    /// The silhouette's color as the GPU reads it for each sprite (`shaders/shows_through_mask.wgsl`): red, green and
    /// blue in 8 bits, linear, clamped to 0 to 1, and an opaque alpha, the lowest byte red. A sprite that does not
    /// show through reads [`NOT_SHOWN_THROUGH`].
    pub(crate) fn gpu_color(self) -> u32 {
        // A half step, then the cast's truncation: rounding; the cast saturates, clamping too.
        let byte = |component: f32| u32::from((component * f32::from(u8::MAX) + 0.5) as u8);
        let Color { red, green, blue } = self.color;
        byte(red) | byte(green) << u8::BITS | byte(blue) << (2 * u8::BITS) | OPAQUE_ALPHA
    }
}

impl Default for ShowsThrough {
    /// Showing through in white.
    fn default() -> Self {
        Self::new(Color::WHITE)
    }
}

/// What a sprite that does not show through reads instead of its color: a zero alpha.
pub(crate) const NOT_SHOWN_THROUGH: u32 = 0;
/// The alpha byte of a sprite that shows through, the highest byte.
const OPAQUE_ALPHA: u32 = (u8::MAX as u32) << (3 * u8::BITS);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_reach_the_gpu_in_eight_bits_red_first_and_opaque() {
        assert_eq!(ShowsThrough::default().gpu_color(), u32::MAX);
        assert_eq!(
            ShowsThrough::new(Color::new(-1.0, 0.5, 2.0)).gpu_color(),
            0xff_ff_80_00
        );
        assert_ne!(
            ShowsThrough::new(Color::default()).gpu_color(),
            NOT_SHOWN_THROUGH,
            "black shows through"
        );
    }
}
