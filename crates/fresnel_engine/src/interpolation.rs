//! The interpolation of the sprites between two ticks.

use fresnel_ecs::{Query, Res};
use fresnel_render::{Placement, Sprite};

use crate::{Position, Time};

/// Places the sprite of each entity that has a position where the frame draws it, between the
/// previous tick and the current one.
pub(crate) fn interpolate_sprites(mut sprites: Query<(&Position, &mut Sprite)>, time: Res<Time>) {
    let alpha = time.alpha();
    for (position, sprite) in &mut sprites {
        sprite.placement = Placement::Free(position.interpolate(alpha));
    }
}
