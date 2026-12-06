//! The interpolation of the sprites and the lights between two ticks.

use fresnel_ecs::{Query, Res};
use fresnel_render::{Light, Placement, Sprite};

use crate::{Position, Time};

/// Places the sprite of each entity that has a position where the frame draws it, between the
/// previous tick and the current one.
pub(crate) fn interpolate_sprites(mut sprites: Query<(&Position, &mut Sprite)>, time: Res<Time>) {
    let alpha = time.alpha();
    for (position, sprite) in &mut sprites {
        sprite.placement = Placement::Free(position.interpolate(alpha));
    }
}

/// Places the light of each entity that has a position where the frame draws the entity,
/// between the previous tick and the current one.
pub(crate) fn interpolate_lights(mut lights: Query<(&Position, &mut Light)>, time: Res<Time>) {
    let alpha = time.alpha();
    for (position, light) in &mut lights {
        light.position = position.interpolate(alpha);
    }
}
