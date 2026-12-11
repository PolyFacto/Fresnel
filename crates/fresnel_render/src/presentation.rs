//! The renderer's presentation systems: what prepares, on the CPU, what the renderer then copies to the GPU.

use fresnel_app::App;
use fresnel_assets::{
    Assets, PackedSprite, ProjectSettings, Scene, SceneRegistry, SceneSpawner, VirtualFileSystem,
    spawn_scenes, update_assets,
};
#[cfg(feature = "dev")]
use fresnel_assets::{ContentWatcher, watch_content};

use crate::animated_sprite::animate_sprites;
use crate::camera::Camera;
use crate::light_list::{LightList, prepare_lights};
use crate::scene::register_scene_components;
use crate::scripting::register_script_components;
use crate::sprite_list::{SpriteList, prepare_sprites};
use crate::sprite_sheet::{SpriteSheets, build_sprite_sheets};
use crate::texture::Texture;

/// Name of the stage of the renderer's presentation systems.
const PREPARE_STAGE: &str = "render.prepare";

/// Adds the renderer's presentation systems to `app`, in a stage after those of the game (`render.prepare`),
/// with the resources they need; does nothing if `app` has them already.
///
/// In order:
///
/// - With the `dev` feature, `assets.watch` watches the content's directories and scans them again after each
///   burst of changes, so that assets reload when their file changes (`ContentWatcher`).
/// - `assets.scenes` collects the scenes loaded in the background, reloads those whose file changed, and starts
///   waiting loads ([`update_assets`]).
/// - `assets.spawn_scenes` spawns the scenes the [`SceneSpawner`] asks for once loaded, and updates their entities
///   when their file reloads ([`spawn_scenes`]).
/// - `render.packed_sprites` collects the packed sprites loaded in the background, reloads those whose file
///   changed, and starts waiting loads ([`update_assets`]).
/// - `render.sprite_sheets` makes the packed sprites that became ready or were reloaded ready to draw, and asks
///   for the albedo of their atlas pages.
/// - `render.textures` does for textures what `render.packed_sprites` does for packed sprites.
/// - `render.animate` advances the time of the [`AnimatedSprite`](crate::AnimatedSprite)s.
/// - `render.sprites` gathers the [`Sprite`](crate::Sprite)s and animated sprites of the world, in parallel, at
///   their interpolated position, and sorts them for the renderer.
/// - `render.lights` gathers the lights of the world: the [`PointLight`](crate::PointLight)s at their
///   interpolated position, the [`DirectionalLight`](crate::DirectionalLight) and the
///   [`AmbientLight`](crate::AmbientLight).
///
/// Without a [`Camera`], it adds the default one; without the [`ProjectSettings`] resource, the default
/// settings; without an [`Assets<Texture>`], [`Assets<PackedSprite>`], [`Assets<Scene>`] or [`SceneSpawner`]
/// resource, an empty one; and without a [`VirtualFileSystem`] resource, the game's content, an empty one too.
/// It makes the engine's components known to the [`SceneRegistry`] resource (`Position`, `Turn`, [`Sprite`](crate::Sprite),
/// [`AnimatedSprite`](crate::AnimatedSprite) and the lights), adding the registry if the game gave none: a game
/// registers its own components in it. Scripts see the lights and sprites ([`PointLight`](crate::PointLight),
/// [`Sprite`](crate::Sprite), [`AnimatedSprite`](crate::AnimatedSprite)), on both sides: write them from the
/// presentation's scripts, which a server does not run (ADR 0060).
///
/// The windowed runner of `fresnel_platform` calls it before the first frame, once the game has added its own
/// systems: games need not call it.
pub fn add_render_systems(app: &mut App) {
    if app.world().resource::<SpriteList>().is_some() {
        return;
    }
    let world = app.world_mut();
    world.insert_resource(SpriteList::default());
    world.insert_resource(LightList::default());
    if world.resource::<Camera>().is_none() {
        world.insert_resource(Camera::default());
    }
    if world.resource::<ProjectSettings>().is_none() {
        world.insert_resource(ProjectSettings::default());
    }
    if world.resource::<Assets<Texture>>().is_none() {
        world.insert_resource(Assets::<Texture>::new());
    }
    if world.resource::<Assets<PackedSprite>>().is_none() {
        world.insert_resource(Assets::<PackedSprite>::new());
    }
    if world.resource::<Assets<Scene>>().is_none() {
        world.insert_resource(Assets::<Scene>::new());
    }
    if world.resource::<SceneSpawner>().is_none() {
        world.insert_resource(SceneSpawner::new());
    }
    let mut registry = world.remove_resource::<SceneRegistry>().unwrap_or_default();
    register_scene_components(&mut registry);
    world.insert_resource(registry);
    register_script_components(world);
    world.insert_resource(SpriteSheets::default());
    if world.resource::<VirtualFileSystem>().is_none() {
        world.insert_resource(VirtualFileSystem::new());
    }
    #[cfg(feature = "dev")]
    world.insert_resource(ContentWatcher::new());
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage(PREPARE_STAGE);
    // Systems that conflict run in the order they are added: assets reload in the frame their file changed, a
    // scene spawns in the frame it became ready, a packed sprite's pages start loading in the frame it became
    // ready, and sprites show the frame's animation.
    #[cfg(feature = "dev")]
    schedule.add_system(world, stage, "assets.watch", watch_content);
    schedule.add_system(world, stage, "assets.scenes", update_assets::<Scene>);
    schedule.add_system(world, stage, "assets.spawn_scenes", spawn_scenes);
    schedule.add_system(
        world,
        stage,
        "render.packed_sprites",
        update_assets::<PackedSprite>,
    );
    schedule.add_system(world, stage, "render.sprite_sheets", build_sprite_sheets);
    schedule.add_system(world, stage, "render.textures", update_assets::<Texture>);
    schedule.add_system(world, stage, "render.animate", animate_sprites);
    schedule.add_system(world, stage, "render.sprites", prepare_sprites);
    schedule.add_system(world, stage, "render.lights", prepare_lights);
}
