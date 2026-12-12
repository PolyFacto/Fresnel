//! The static world kept in step with its pieces: baked again at the start of a tick whenever a piece was placed,
//! moved, turned, removed or its collision reloaded (ADR 0056).

use std::collections::HashMap;

use fresnel_app::{App, Position, Turn};
use fresnel_assets::{
    Assets, CollisionMesh, Handle, SceneRegistry, SceneSpawner, VirtualFileSystem, update_assets,
};
use fresnel_core::info;
use fresnel_core::math::Vec3;
use fresnel_ecs::{Entity, Query, Res, ResMut, Resource};

use crate::{PlacedMesh, StaticCollider, StaticWorld, register_scene_components};

/// Name of the simulation stage keeping the static world in step with its pieces, and of its system; the bake
/// itself is the zone `physics.bake`, nested in it when it runs.
const STATIC_WORLD: &str = "physics.static_world";
/// Name of the presentation stage loading and reloading the collision meshes, and of its system.
const COLLISION_MESHES: &str = "physics.collision_meshes";

/// A piece of the static world as the bake saw it: what, when it changes, bakes the world again.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Piece {
    entity: Entity,
    mesh: Handle<CollisionMesh>,
    position: Vec3,
    turn: Turn,
    /// Whether its mesh was loaded: a piece whose mesh is not is left out of the world until it is.
    is_ready: bool,
}

/// The pieces the static world was baked from, a resource of the bake's system.
#[derive(Debug, Default)]
struct BakedPieces {
    /// The pieces of the last bake, in the order of the pieces' query.
    pieces: Vec<Piece>,
    /// The pieces now, gathered at each tick into this buffer, kept between ticks.
    current: Vec<Piece>,
    /// How many entries of [`Assets::reloaded`] the last bake saw.
    reloads_seen: usize,
}

impl Resource for BakedPieces {}

/// Marks an app whose collision meshes load and reload ([`add_collision_meshes`]).
#[derive(Debug)]
struct CollisionMeshesLoad;

impl Resource for CollisionMeshesLoad {}

/// Adds the static world to `app`: a [`StaticWorld`] resource, baked at the start of each tick from the entities
/// with a [`StaticCollider`] and a [`Position`] (turned by their [`Turn`], if any) whenever one of them was
/// spawned, moved, turned or despawned, or its collision mesh loaded or reloaded since the last bake. Pieces are
/// baked in the order of their scenes and their numbers in them (`SceneSpawner::spawned`), then those spawned
/// otherwise in the order of the query: the same level always gives the same world.
///
/// It also adds what the bake reads when the app does not hold it yet: the collision meshes, loaded and reloaded
/// once per frame ([`add_collision_meshes`]), a `SceneSpawner`, a `VirtualFileSystem`, and the physics' scene
/// components ([`register_scene_components`]). Call it before adding the game's simulation stages, which then see
/// the world baked from the tick's pieces. Calling it again does nothing.
pub fn add_static_world(app: &mut App) {
    if app.world().resource::<StaticWorld>().is_some() {
        return;
    }
    add_collision_meshes(app);
    let world = app.world_mut();
    world.insert_resource(StaticWorld::new());
    world.insert_resource(BakedPieces::default());
    if world.resource::<SceneSpawner>().is_none() {
        world.insert_resource(SceneSpawner::new());
    }
    if world.resource::<VirtualFileSystem>().is_none() {
        world.insert_resource(VirtualFileSystem::new());
    }
    let mut registry = world.remove_resource::<SceneRegistry>().unwrap_or_default();
    register_scene_components(&mut registry);
    world.insert_resource(registry);
    let (schedule, world) = app.simulation_mut();
    let stage = schedule.add_stage(STATIC_WORLD);
    schedule.add_system(world, stage, STATIC_WORLD, bake_static_world);
}

/// Has the collision meshes of `app` load and reload, once per frame: an `Assets<CollisionMesh>` resource, if the
/// app does not hold one yet, updated by a presentation stage. What an app needs to see its pieces' collision
/// without simulating it: an editor drawing it ([`add_static_world`] adds it). Calling it again does nothing.
pub fn add_collision_meshes(app: &mut App) {
    if app.world().resource::<CollisionMeshesLoad>().is_some() {
        return;
    }
    let world = app.world_mut();
    world.insert_resource(CollisionMeshesLoad);
    if world.resource::<Assets<CollisionMesh>>().is_none() {
        world.insert_resource(Assets::<CollisionMesh>::new());
    }
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage(COLLISION_MESHES);
    schedule.add_system(
        world,
        stage,
        COLLISION_MESHES,
        update_assets::<CollisionMesh>,
    );
}

/// Bakes the static world again if one of its pieces changed since the last bake.
fn bake_static_world(
    colliders: Query<(Entity, &StaticCollider, &Position, Option<&Turn>)>,
    meshes: Res<Assets<CollisionMesh>>,
    spawner: Res<SceneSpawner>,
    mut world: ResMut<StaticWorld>,
    mut baked: ResMut<BakedPieces>,
) {
    let baked = &mut *baked;
    baked.current.clear();
    baked.current.extend(
        colliders
            .iter()
            .map(|(entity, collider, position, turn)| Piece {
                entity,
                mesh: collider.mesh,
                position: position.current,
                turn: turn.copied().unwrap_or_default(),
                is_ready: meshes.get(collider.mesh).is_some(),
            }),
    );
    let reloads = meshes.reloaded().len();
    if baked.current == baked.pieces && reloads == baked.reloads_seen {
        return;
    }
    baked.reloads_seen = reloads;
    std::mem::swap(&mut baked.pieces, &mut baked.current);
    // Only looked up, never iterated: the order comes from the spawner.
    let ranks: HashMap<Entity, usize> = spawner
        .spawned()
        .enumerate()
        .map(|(rank, entity)| (entity, rank))
        .collect();
    let mut ordered: Vec<&Piece> = baked.pieces.iter().collect();
    // Stable: pieces spawned otherwise than by a scene keep the query's order.
    ordered.sort_by_key(|piece| ranks.get(&piece.entity).copied().unwrap_or(usize::MAX));
    let summary = world.bake(ordered.into_iter().filter_map(|piece| {
        Some(PlacedMesh {
            mesh: meshes.get(piece.mesh)?,
            position: piece.position,
            turn: piece.turn,
        })
    }));
    info!(
        "static world baked: {} pieces, {} triangles, {} vertices welded, {} edges split, {} faces inside left out",
        summary.pieces,
        summary.triangles,
        summary.welded_vertices,
        summary.split_edges,
        summary.inner_faces
    );
}
