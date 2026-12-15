//! The renderer's presentation systems: what prepares, on the CPU, what the renderer then copies to the GPU.

use fresnel_app::App;
use fresnel_assets::{
    Assets, PackedSprite, ProjectSettings, Scene, SceneRegistry, SceneSpawner, ShadowMesh,
    VirtualFileSystem, spawn_scenes, update_assets,
};
#[cfg(feature = "dev")]
use fresnel_assets::{ContentWatcher, watch_content};
use fresnel_volumes::add_volumes;

use crate::ambient_light::{AmbientVolumes, prepare_ambient};
use crate::animated_sprite::animate_sprites;
use crate::camera::Camera;
use crate::decal::{DecalLimit, DecalOrder, age_decals};
use crate::decal_list::{DecalList, prepare_decals};
use crate::fog::{FogVolumes, prepare_fog};
use crate::light_list::{LightList, prepare_lights};
use crate::mesh_casters::{MeshCasters, prepare_mesh_casters};
use crate::post_process::{FramePostProcess, blend_post_process};
use crate::scene::register_scene_components;
use crate::scripting::register_script_components;
use crate::sprite_list::{SpriteList, prepare_sprites};
use crate::sprite_sheet::{SpriteSheets, build_sprite_sheets};
use crate::texture::Texture;
#[cfg(feature = "dev")]
use crate::volume_lines::{VolumeLines, draw_volumes};

/// Name of the stage of the renderer's presentation systems.
const PREPARE_STAGE: &str = "render.prepare";
/// Name of the stage blending the post-processing, and of its only system.
const POST_PROCESS: &str = "render.post_process";
/// Name of the simulation's stage aging the decals, and of its only system.
const AGE_DECALS: &str = "render.age_decals";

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
///   for the layers of their atlas pages and their shadow mesh.
/// - `render.textures` does for textures what `render.packed_sprites` does for packed sprites, and
///   `render.shadow_meshes` for the shadow meshes.
/// - `render.animate` advances the time of the [`AnimatedSprite`](crate::AnimatedSprite)s.
/// - `render.sprites` gathers the [`Sprite`](crate::Sprite)s and animated sprites of the world, in parallel, at
///   their interpolated position, with the color they show through what hides them in
///   ([`ShowsThrough`](crate::ShowsThrough)), and sorts them for the renderer.
/// - `render.decals` gathers the [`Decal`](crate::Decal)s of the world, at their interpolated position and fade,
///   oldest first.
/// - `render.mesh_casters` places the shadow meshes of the animated sprites whose model has one, as each sprite
///   shows its model, and bakes them into the triangles the shadow maps draw, whenever one of them changed.
/// - `render.lights` gathers the lights of the world: the [`PointLight`](crate::PointLight)s and
///   [`SpotLight`](crate::SpotLight)s at their interpolated position, and the
///   [`DirectionalLight`](crate::DirectionalLight).
/// - `render.ambient` gathers the scene's [`AmbientLight`](crate::AmbientLight) and the volumes carrying one, at
///   their interpolated position, in the order they apply: the renderer blends them at each lit point.
/// - `render.fog` gathers the volumes carrying a [`Fog`](crate::Fog), at their interpolated position, in the order
///   they apply: the renderer blends them at each fogged point.
/// - With the `dev` feature, `render.volume_lines` draws the volumes' shapes and margins, which the volumes' debug
///   view shows.
///
/// The simulation gains a stage, `render.age_decals`, aging the decals at each tick: those with a lifetime fade out at
/// its end, the oldest of them beyond the [`DecalLimit`] resource (added if the game gave none) fade out at once,
/// then each is removed with its entity.
///
/// Before that stage, the volumes' (`volumes.weigh`, `fresnel_volumes::add_volumes`) weighs the volumes at the
/// camera's target, or at the game's `VolumeReference`, into the `VolumeWeights` resource; scene files and
/// scripts know `Volume`, and the presentation's scripts read the weights (`volumes.weight`). Then
/// `render.post_process`, a stage of its own, blends the [`PostProcess`](crate::PostProcess) of the volumes as their
/// weights say into the [`FramePostProcess`] resource the renderer reads.
///
/// Without a [`Camera`], it adds the default one; without the [`ProjectSettings`] resource, the default
/// settings; without an [`Assets<Texture>`], [`Assets<PackedSprite>`], [`Assets<ShadowMesh>`],
/// [`Assets<Scene>`] or [`SceneSpawner`] resource, an empty one; and without a [`VirtualFileSystem`] resource, the game's content, an empty one too.
/// It makes the engine's components known to the [`SceneRegistry`] resource (`Position`, `Turn`, [`Sprite`](crate::Sprite),
/// [`AnimatedSprite`](crate::AnimatedSprite), [`ShowsThrough`](crate::ShowsThrough), the lights and
/// [`PostProcess`](crate::PostProcess) and [`Fog`](crate::Fog)), adding the registry if the game gave none: a game registers its own
/// components in it. Scripts see the lights, sprites and post-processing ([`PointLight`](crate::PointLight),
/// [`SpotLight`](crate::SpotLight), [`AmbientLight`](crate::AmbientLight), [`Sprite`](crate::Sprite),
/// [`AnimatedSprite`](crate::AnimatedSprite), [`ShowsThrough`](crate::ShowsThrough),
/// [`PostProcess`](crate::PostProcess), [`Fog`](crate::Fog)), on both sides: write them from the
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
    world.insert_resource(DecalList::default());
    world.insert_resource(DecalOrder::default());
    if world.resource::<DecalLimit>().is_none() {
        world.insert_resource(DecalLimit::default());
    }
    world.insert_resource(LightList::default());
    world.insert_resource(MeshCasters::default());
    world.insert_resource(FramePostProcess::default());
    world.insert_resource(AmbientVolumes::default());
    world.insert_resource(FogVolumes::default());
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
    if world.resource::<Assets<ShadowMesh>>().is_none() {
        world.insert_resource(Assets::<ShadowMesh>::new());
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
    {
        world.insert_resource(ContentWatcher::new());
        world.insert_resource(VolumeLines::default());
    }
    add_volumes(app, |world| {
        world
            .resource::<Camera>()
            .map_or_else(|| Camera::default().target, |camera| camera.target)
    });
    let (schedule, world) = app.simulation_mut();
    let stage = schedule.add_stage(AGE_DECALS);
    schedule.add_system(world, stage, AGE_DECALS, age_decals);
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage(POST_PROCESS);
    schedule.add_exclusive_system(stage, POST_PROCESS, |world, _| blend_post_process(world));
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
    schedule.add_system(
        world,
        stage,
        "render.shadow_meshes",
        update_assets::<ShadowMesh>,
    );
    schedule.add_system(world, stage, "render.animate", animate_sprites);
    schedule.add_system(world, stage, "render.sprites", prepare_sprites);
    schedule.add_system(world, stage, "render.decals", prepare_decals);
    schedule.add_system(world, stage, "render.mesh_casters", prepare_mesh_casters);
    schedule.add_system(world, stage, "render.lights", prepare_lights);
    schedule.add_system(world, stage, "render.ambient", prepare_ambient);
    schedule.add_system(world, stage, "render.fog", prepare_fog);
    #[cfg(feature = "dev")]
    schedule.add_system(world, stage, "render.volume_lines", draw_volumes);
}
