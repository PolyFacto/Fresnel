//! The scenes spawned into the world, and the system that spawns them once loaded and keeps their entities in
//! step with their files.

use std::collections::BTreeMap;

use fresnel_core::profile_scope;
use fresnel_ecs::{Commands, Entity, Res, Resource, World};

use super::registry::SceneRegistry;
use super::sync::{SyncCounts, sync};
use super::{FIRST_NUMBER, Scene};
use crate::{Assets, Handle, LoadState, VirtualFileSystem, VirtualPath};

/// The scenes to spawn into the world, and the entity each of their entities became: a resource.
///
/// [`spawn`](Self::spawn) asks for a scene; the [`spawn_scenes`] system spawns its entities once it is loaded,
/// all or nothing: if a component of the file cannot be read, none of its entities appears, and each problem is
/// logged with its line. With hot reload, when the file changes, its entities are updated **in place, by number**:
/// those still in the file keep their [`Entity`], so the game's references to them stay valid; those no longer in
/// it are despawned, and new ones spawned. A file that cannot be read leaves the world as it was.
///
/// ```no_run
/// use fresnel_assets::{Assets, Scene, SceneSpawner, VirtualFileSystem, VirtualPath};
/// use fresnel_ecs::World;
///
/// # fn main() -> Result<(), fresnel_assets::Error> {
/// let mut world = World::new();
/// let mut content = VirtualFileSystem::new();
/// content.mount_directory("base", "content")?;
/// let mut scenes = Assets::<Scene>::new();
/// let village = scenes.load(&content, &VirtualPath::new("scenes/village.scene.ron")?);
/// let mut spawner = SceneSpawner::new();
/// spawner.spawn(village); // its entities appear once the file is loaded
/// world.insert_resource(scenes);
/// world.insert_resource(spawner);
/// world.insert_resource(content);
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Default)]
pub struct SceneSpawner {
    /// In the order they were asked for.
    scenes: Vec<SpawnedScene>,
    /// How many entries of [`Assets::reloaded`] were already handled.
    reloads_seen: usize,
}

/// A scene asked for.
#[derive(Debug)]
struct SpawnedScene {
    scene: Handle<Scene>,
    /// Its entities, by number in the file, once it was first spawned or tried to be; `None` before.
    entities: Option<BTreeMap<u32, Entity>>,
    /// The lowest number none of its entities ever had, in its file or added since.
    first_unused: u32,
}

impl Resource for SceneSpawner {}

impl SceneSpawner {
    /// No scene.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Spawns the entities of `scene` once it is loaded, and keeps them in step with its file. A scene asked for
    /// again is spawned once.
    pub fn spawn(&mut self, scene: Handle<Scene>) {
        if self.find(scene).is_none() {
            self.scenes.push(SpawnedScene {
                scene,
                entities: None,
                first_unused: FIRST_NUMBER,
            });
        }
    }

    /// The entity that the entity numbered `id` in the file of `scene` became, once spawned.
    #[must_use]
    pub fn entity(&self, scene: Handle<Scene>, id: u32) -> Option<Entity> {
        self.entities(scene)?.get(&id).copied()
    }

    /// The entities `scene` spawned, each with its number in the file, by number: none before it spawned.
    pub fn numbered(&self, scene: Handle<Scene>) -> impl Iterator<Item = (u32, Entity)> + '_ {
        self.entities(scene)
            .into_iter()
            .flat_map(|entities| entities.iter().map(|(&id, &entity)| (id, entity)))
    }

    /// Every entity the scenes spawned, in a stable order: scenes in the order they were asked for, the entities
    /// of each by number in its file. A scene's file reloaded gives its entities the same order as if it had
    /// been loaded so the first time: what depends on the order of a level's entities (the static world's bake)
    /// follows it.
    pub fn spawned(&self) -> impl Iterator<Item = Entity> + '_ {
        self.scenes
            .iter()
            .filter_map(|spawned| spawned.entities.as_ref())
            .flat_map(|entities| entities.values().copied())
    }

    /// The number the next entity added to `scene` takes ([`spawn_scene_entity`]): above every number its entities
    /// ever had, in its file or added since, so that what refers to one never finds another. `None` until the scene
    /// spawned.
    #[must_use]
    pub fn first_unused(&self, scene: Handle<Scene>) -> Option<u32> {
        let spawned = self.find(scene)?;
        spawned.entities.as_ref()?;
        Some(spawned.first_unused)
    }

    /// Stops spawning `scene` and keeping it in step with its file; returns the entities it spawned, by number.
    fn remove(&mut self, scene: Handle<Scene>) -> Option<BTreeMap<u32, Entity>> {
        let position = self
            .scenes
            .iter()
            .position(|spawned| spawned.scene == scene)?;
        self.scenes.remove(position).entities
    }

    /// The entities of `scene`, by number in its file, once it was spawned.
    pub(super) fn entities(&self, scene: Handle<Scene>) -> Option<&BTreeMap<u32, Entity>> {
        self.find(scene)?.entities.as_ref()
    }

    fn find(&self, scene: Handle<Scene>) -> Option<&SpawnedScene> {
        self.scenes.iter().find(|spawned| spawned.scene == scene)
    }

    fn find_mut(&mut self, scene: Handle<Scene>) -> Option<&mut SpawnedScene> {
        self.scenes
            .iter_mut()
            .find(|spawned| spawned.scene == scene)
    }

    /// Whether a scene is to be spawned, or updated, now.
    fn is_due(&self, scenes: &Assets<Scene>) -> bool {
        scenes.reloaded().len() > self.reloads_seen
            || self
                .scenes
                .iter()
                .any(|spawned| is_ready_to_spawn(spawned, scenes))
    }

    /// The scenes to spawn, or update, now, as indices of `self.scenes`: those ready and never spawned, and those
    /// spawned whose file reloaded since the previous call.
    fn take_due(&mut self, scenes: &Assets<Scene>) -> Vec<usize> {
        let reloaded = scenes
            .reloaded()
            .get(self.reloads_seen..)
            .unwrap_or_default();
        self.reloads_seen = scenes.reloaded().len();
        (0..self.scenes.len())
            .filter(|&index| {
                let spawned = &self.scenes[index];
                is_ready_to_spawn(spawned, scenes)
                    || (spawned.entities.is_some() && reloaded.contains(&spawned.scene))
            })
            .collect()
    }

    /// Spawns, or updates, the scenes due now in `world`.
    fn sync_due(&mut self, world: &mut World, registry: &SceneRegistry, files: &VirtualFileSystem) {
        let due: Vec<(usize, Scene, Option<VirtualPath>)> = {
            let Some(scenes) = world.resource::<Assets<Scene>>() else {
                return;
            };
            self.take_due(scenes)
                .into_iter()
                .filter_map(|index| {
                    let handle = self.scenes[index].scene;
                    Some((
                        index,
                        scenes.get(handle)?.clone(),
                        scenes.path(handle).cloned(),
                    ))
                })
                .collect()
        };
        for (index, scene, path) in due {
            let spawned = &mut self.scenes[index];
            let is_first = spawned.entities.is_none();
            let entities = spawned.entities.get_or_insert_default();
            let result = sync(world, registry, files, &scene, entities);
            if result.is_ok() {
                spawned.first_unused = spawned.first_unused.max(scene.first_unused);
            }
            report(path.as_ref(), is_first, &result);
        }
    }
}

fn is_ready_to_spawn(spawned: &SpawnedScene, scenes: &Assets<Scene>) -> bool {
    spawned.entities.is_none() && scenes.state(spawned.scene) == Some(LoadState::Ready)
}

/// Logs what spawning, or updating (unless `is_first`), the scene of `path` did.
fn report(
    path: Option<&VirtualPath>,
    is_first: bool,
    result: &Result<SyncCounts, Vec<super::SceneProblem>>,
) {
    let name = path.map_or_else(|| "made in code".to_owned(), ToString::to_string);
    match (result, is_first) {
        (Ok(counts), true) => {
            fresnel_core::info!("scene `{name}`: {} entities spawned", counts.spawned);
        }
        (Ok(counts), false) => fresnel_core::info!(
            "scene `{name}` reloaded: {} spawned, {} updated, {} despawned",
            counts.spawned,
            counts.updated,
            counts.despawned
        ),
        (Err(problems), true) => {
            for problem in problems {
                fresnel_core::error!("cannot spawn scene `{name}`: {problem}");
            }
        }
        (Err(problems), false) => {
            for problem in problems {
                fresnel_core::error!(
                    "cannot update scene `{name}`: {problem}; its entities stay as they were"
                );
            }
        }
    }
}

/// Despawns the entities `scene` spawned that are still alive, and forgets it: the world's [`SceneSpawner`] no
/// longer keeps it in step with its file. An editor closing a scene calls it. Nothing happens if the spawner never
/// asked for `scene`, or if the world holds no spawner.
pub fn despawn_scene(world: &mut World, scene: Handle<Scene>) {
    let Some(entities) = world
        .resource_mut::<SceneSpawner>()
        .and_then(|spawner| spawner.remove(scene))
    else {
        return;
    };
    for entity in entities.into_values() {
        // An entity the game despawned already is no error.
        let _ = world.despawn(entity);
    }
}

/// Spawns an entity with no component as the entity numbered `number` of `scene`, in `world`: saved with the
/// scene from then on, and despawned with it. Numbers are never reused: later entities of the scene take higher ones
/// ([`SceneSpawner::first_unused`]). The editor adds the entities it creates this way.
///
/// `None`, and nothing spawned, if the world's [`SceneSpawner`] has not spawned `scene`, or a live entity of it
/// already has the number.
pub fn spawn_scene_entity(world: &mut World, scene: Handle<Scene>, number: u32) -> Option<Entity> {
    // Out of the world while the entity is spawned, and put back after.
    let mut spawner = world.remove_resource::<SceneSpawner>()?;
    let spawned = spawner.find_mut(scene).and_then(|spawned| {
        let entities = spawned.entities.as_mut()?;
        if entities
            .get(&number)
            .is_some_and(|&held| world.is_alive(held))
        {
            return None;
        }
        let entity = world.spawn(());
        entities.insert(number, entity);
        spawned.first_unused = spawned.first_unused.max(number.saturating_add(1));
        Some(entity)
    });
    world.insert_resource(spawner);
    spawned
}

/// Despawns the entity numbered `number` of `scene` from `world`, and forgets it: no longer saved with the scene,
/// its number never given to another entity. Returns whether the scene had such an entity, alive.
pub fn despawn_scene_entity(world: &mut World, scene: Handle<Scene>, number: u32) -> bool {
    let Some(entity) = world
        .resource_mut::<SceneSpawner>()
        .and_then(|spawner| spawner.find_mut(scene))
        .and_then(|spawned| spawned.entities.as_mut())
        .and_then(|entities| entities.remove(&number))
    else {
        return false;
    };
    world.despawn(entity).is_ok()
}

/// System spawning the scenes the [`SceneSpawner`] resource asks for once they are loaded, and updating their
/// entities when their file reloads (see [`SceneSpawner`]).
///
/// The entities change when the stage's commands apply: they exist from the next stage on. Their components are
/// read through the [`SceneRegistry`] resource, and the assets they name load from the [`VirtualFileSystem`]
/// resource: a stage without either fails (`MissingResource`), rather than spawning nothing without a word.
pub fn spawn_scenes(
    spawner: Res<SceneSpawner>,
    scenes: Res<Assets<Scene>>,
    // Read by the command, when it applies: asked for here so that the stage checks they exist.
    _registry: Res<SceneRegistry>,
    _files: Res<VirtualFileSystem>,
    mut commands: Commands,
) {
    if spawner.is_due(&scenes) {
        commands.add(sync_due_scenes);
    }
}

/// Spawns, or updates, the scenes due now: the change [`spawn_scenes`] records.
fn sync_due_scenes(world: &mut World) {
    profile_scope!("assets.scenes.spawn");
    // Taken out of the world while its entities change, and put back after.
    let Some(mut spawner) = world.remove_resource::<SceneSpawner>() else {
        return;
    };
    let registry = world.remove_resource::<SceneRegistry>();
    let files = world.remove_resource::<VirtualFileSystem>();
    if let (Some(registry), Some(files)) = (&registry, &files) {
        spawner.sync_due(world, registry, files);
    }
    world.insert_resource(spawner);
    if let Some(registry) = registry {
        world.insert_resource(registry);
    }
    if let Some(files) = files {
        world.insert_resource(files);
    }
}
