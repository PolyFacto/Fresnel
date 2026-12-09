//! The renderer's presentation systems: what prepares, on the CPU, what the renderer then copies to the GPU.

use fresnel_app::App;
use fresnel_assets::{Assets, VirtualFileSystem, update_assets};
#[cfg(feature = "dev")]
use fresnel_assets::{ContentWatcher, watch_content};

use crate::camera::Camera;
use crate::sprite_list::{SpriteList, prepare_sprites};
use crate::texture::Texture;

/// Name of the stage of the renderer's presentation systems.
const PREPARE_STAGE: &str = "render.prepare";

/// Adds the renderer's presentation systems to `app`, in a stage after those of the game (`render.prepare`),
/// with the resources they need; does nothing if `app` has them already.
///
/// `render.sprites` gathers the [`Sprite`](crate::Sprite)s of the world, in parallel, at their interpolated
/// position, and sorts them for the renderer. Without a [`Camera`], it adds the default one.
///
/// `render.textures` collects the textures loaded in the background, reloads those whose file changed, and starts
/// waiting loads ([`update_assets`]). Without an [`Assets<Texture>`] resource, it adds an empty one, and without
/// a [`VirtualFileSystem`] resource, the game's content, an empty one too.
///
/// With the `dev` feature, `assets.watch` runs first: it watches the content's directories and scans them again
/// after each burst of changes, so that textures reload when their file changes (`ContentWatcher`).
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
    if world.resource::<Assets<Texture>>().is_none() {
        world.insert_resource(Assets::<Texture>::new());
    }
    if world.resource::<VirtualFileSystem>().is_none() {
        world.insert_resource(VirtualFileSystem::new());
    }
    #[cfg(feature = "dev")]
    world.insert_resource(ContentWatcher::new());
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage(PREPARE_STAGE);
    // Before the textures' update, which reads the content it refreshes: textures reload in the same frame.
    #[cfg(feature = "dev")]
    schedule.add_system(world, stage, "assets.watch", watch_content);
    schedule.add_system(world, stage, "render.sprites", prepare_sprites);
    schedule.add_system(world, stage, "render.textures", update_assets::<Texture>);
}
