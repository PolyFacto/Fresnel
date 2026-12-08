//! The renderer's presentation systems: what prepares, on the CPU, what the renderer then copies to the GPU.

use fresnel_app::App;

use crate::camera::Camera;
use crate::sprite_list::{SpriteList, prepare_sprites};

/// Name of the stage of the renderer's presentation systems.
const PREPARE_STAGE: &str = "render.prepare";

/// Adds the renderer's presentation systems to `app`, in a stage after those of the game (`render.prepare`),
/// with the resources they need; does nothing if `app` has them already.
///
/// `render.sprites` gathers the [`Sprite`](crate::Sprite)s of the world, in parallel, at their interpolated
/// position, and sorts them for the renderer. Without a [`Camera`], it adds the default one.
///
/// The windowed runner of `fresnel_platform` calls it before the first frame, once the game has added its own
/// systems: games need not call it.
pub fn add_render_systems(app: &mut App) {
    if app.world().resource::<SpriteList>().is_some() {
        return;
    }
    let world = app.world_mut();
    world.insert_resource(SpriteList::default());
    if world.resource::<Camera>().is_none() {
        world.insert_resource(Camera::default());
    }
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage(PREPARE_STAGE);
    schedule.add_system(world, stage, "render.sprites", prepare_sprites);
}
