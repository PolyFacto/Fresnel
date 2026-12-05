//! The animation of the sprites, once per frame.

use fresnel_anim::{Animator, play_animations};
use fresnel_assets::Assets;
use fresnel_ecs::{Query, Res, ResMut};
use fresnel_render::Sprite;

use crate::Time;

/// Advances the animation of each entity that has an [`Animator`] by the time of the frame, and
/// shows its frame on its sprite.
pub(crate) fn animate_sprites(
    mut sprites: Query<(&mut Animator, &mut Sprite)>,
    mut assets: ResMut<Assets>,
    time: Res<Time>,
) {
    play_animations(&mut sprites, &mut assets, time.delta());
}
