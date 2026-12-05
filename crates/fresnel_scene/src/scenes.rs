//! The scenes spawned into a world: each spawn is an instance, which knows every entity it spawned,
//! so that it can despawn them, spawn them again when its files change, and leave the groups out
//! of a save.

use std::collections::HashSet;
use std::fmt;

use fresnel_assets::{Assets, Handle, LoadState};
use fresnel_ecs::{Entity, Resource, SerialiseError, TypeRegistry, World};
use fresnel_math::Vec3;
use fresnel_spatial::Position;

use crate::include::Include;
use crate::scene::Scene;

/// Names a scene spawned by [`Scenes::spawn`].
///
/// Once the scene is despawned, its identifier stays harmless, even after a new scene reuses its
/// index: [`Scenes::state`] returns `None`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SceneId {
    index: u32,
    generation: u32,
}

/// Where a scene spawned by [`Scenes::spawn`] stands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SceneState {
    /// The file of the scene, or of a group it includes, is still loading: its entities are not
    /// spawned yet.
    Loading,
    /// Its entities, and those of the groups it includes, are spawned.
    Spawned,
    /// It could not spawn: [`Scenes::error`] says why. It is tried again when one of its files
    /// changes, with the hot reload of the assets.
    Failed,
}

/// Why a scene could not spawn, given by [`Scenes::error`].
///
/// Its message names the file at fault, and says what went wrong.
#[derive(Clone, Debug)]
pub struct SceneError {
    message: String,
}

impl SceneError {
    fn new(message: impl fmt::Display) -> Self {
        Self {
            message: message.to_string(),
        }
    }
}

impl fmt::Display for SceneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SceneError {}

/// The scenes spawned into a world: spawns them once their files are loaded, despawns them with
/// every entity they spawned, spawns them again when their files change, and saves the world as a
/// scene.
///
/// ```no_run
/// # use std::sync::Arc;
/// # use fresnel_assets::{AssetConfig, Assets};
/// # use fresnel_ecs::{TypeRegistry, World};
/// # use fresnel_jobs::{JobConfig, JobSystem};
/// use fresnel_scene::{Scene, SceneLoader, Scenes};
///
/// # let jobs = Arc::new(JobSystem::new(JobConfig::default()).unwrap());
/// # let mut assets = Assets::new(jobs, AssetConfig::new("assets")).unwrap();
/// # let mut world = World::new();
/// assets.register_loader(SceneLoader);
/// let mut scenes = Scenes::new(TypeRegistry::new());
/// let forest = scenes.spawn(assets.load::<Scene>("levels/forest.scene"));
/// // Once per frame:
/// assets.update();
/// scenes.update(&mut world, &mut assets);
/// ```
///
/// It is a [`Resource`], which `fresnel_engine` keeps in the world of a game and updates once per
/// frame.
pub struct Scenes {
    /// The types the scenes may hold, [`Include`] and [`Position`] included.
    types: TypeRegistry,
    slots: Vec<Slot>,
    /// Free indices, reused last in, first out.
    free: Vec<u32>,
}

impl Resource for Scenes {}

/// The scene spawned at one index, if any, and how many times the index was freed.
struct Slot {
    generation: u32,
    instance: Option<Instance>,
}

/// A scene spawned into the world.
struct Instance {
    scene: Handle<Scene>,
    status: Status,
    /// Every entity spawned: those of the scene first, then those of its groups.
    entities: Vec<Entity>,
    /// How many of `entities` come from the scene itself rather than from its groups.
    own: usize,
    /// The scene and every group it includes, directly or not, as of the last time its files were
    /// checked: a change of one of them spawns the scene again.
    files: Vec<Handle<Scene>>,
}

enum Status {
    Loading,
    Spawned,
    Failed(SceneError),
}

impl Scenes {
    /// Makes an empty set of scenes, which reads the scenes with `types`.
    ///
    /// `types` holds every component and resource type the scenes of the game hold. [`Include`]
    /// and [`Position`] are added to it.
    ///
    /// # Panics
    ///
    /// Panics if `types` holds another component type under the name `include` or `position`.
    #[must_use]
    pub fn new(mut types: TypeRegistry) -> Self {
        types
            .register_component::<Include>()
            .register_component::<Position>();
        Self {
            types,
            slots: Vec::new(),
            free: Vec::new(),
        }
    }

    /// Spawns the scene of `scene` into the world, once its file and the files of the groups it
    /// includes are loaded, and returns its identifier right away.
    ///
    /// [`update`](Self::update) spawns its entities.
    ///
    /// # Panics
    ///
    /// Panics if 2³² scenes are already spawned.
    pub fn spawn(&mut self, scene: Handle<Scene>) -> SceneId {
        let instance = Instance {
            scene,
            status: Status::Loading,
            entities: Vec::new(),
            own: 0,
            files: vec![scene],
        };
        if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            slot.instance = Some(instance);
            SceneId {
                index,
                generation: slot.generation,
            }
        } else {
            let index = u32::try_from(self.slots.len()).expect("fewer than 2³² scenes");
            self.slots.push(Slot {
                generation: 0,
                instance: Some(instance),
            });
            SceneId {
                index,
                generation: 0,
            }
        }
    }

    /// Spawns the scenes whose files are loaded, and spawns again those whose files changed.
    ///
    /// Called once per frame, after [`Assets::update`]. A scene whose file, or the file of a group
    /// it includes, is loaded again by the hot reload of the assets is despawned, then spawned
    /// again from the new version: its entities get new handles, and lose the changes made to
    /// them since they were spawned.
    ///
    /// A scene that fails is logged, and leaves the world as it was: every file of the scene is
    /// read apart from the world before any of it is spawned.
    ///
    /// The handles the scenes hold are read from the paths of their assets, which are loaded
    /// through `assets`.
    ///
    /// # Panics
    ///
    /// Panics if a scene was spawned from a handle made by another [`Assets`], if an `Assets` is
    /// already writing or reading its handles on the current thread, or as [`World::read_text`]
    /// does: if the world holds another type under the name of a type of a scene, or if the drop of
    /// a resource that a scene replaces panics.
    pub fn update(&mut self, world: &mut World, assets: &mut Assets) {
        fresnel_profile::zone!("scenes update");
        let reloaded: Vec<Handle<Scene>> = assets.reloaded::<Scene>().collect();
        if !reloaded.is_empty() {
            for instance in self.instances_mut() {
                if instance.files.iter().any(|file| reloaded.contains(file)) {
                    despawn_entities(world, instance);
                    instance.status = Status::Loading;
                }
            }
        }
        let Self { types, slots, .. } = self;
        for instance in slots.iter_mut().filter_map(|slot| slot.instance.as_mut()) {
            if matches!(instance.status, Status::Loading) {
                spawn_when_loaded(instance, types, world, assets);
            }
        }
    }

    /// Despawns the scene `id`, with every entity it spawned that is still alive, and returns
    /// whether `id` named a scene. A scene despawned while it is loading never spawns.
    pub fn despawn(&mut self, world: &mut World, id: SceneId) -> bool {
        let Some(slot) = self.slots.get_mut(id.index as usize) else {
            return false;
        };
        if slot.generation != id.generation {
            return false;
        }
        let Some(mut instance) = slot.instance.take() else {
            return false;
        };
        despawn_entities(world, &mut instance);
        // After 2³² reuses of one index, an identifier kept all along would name the new scene
        // again: no game keeps one that long.
        slot.generation = slot.generation.wrapping_add(1);
        self.free.push(id.index);
        true
    }

    /// Where the scene `id` stands, or `None` if it was despawned.
    #[must_use]
    pub fn state(&self, id: SceneId) -> Option<SceneState> {
        self.instance(id).map(|instance| match instance.status {
            Status::Loading => SceneState::Loading,
            Status::Spawned => SceneState::Spawned,
            Status::Failed(_) => SceneState::Failed,
        })
    }

    /// Every entity the scene `id` spawned: those of the scene first, then those of the groups it
    /// includes. Empty until it is spawned.
    ///
    /// The entities despawned since are still listed: [`World::contains`] tells whether one is
    /// still alive.
    #[must_use]
    pub fn entities(&self, id: SceneId) -> &[Entity] {
        self.instance(id)
            .map_or(&[], |instance| instance.entities.as_slice())
    }

    /// Why the scene `id` could not spawn, if it failed.
    #[must_use]
    pub fn error(&self, id: SceneId) -> Option<&SceneError> {
        match &self.instance(id)?.status {
            Status::Failed(error) => Some(error),
            Status::Loading | Status::Spawned => None,
        }
    }

    /// Writes the world as a scene: its resources, and its entities in the text format of the ECS,
    /// with their components whose type is serialised.
    ///
    /// The handles the components and the resources hold are written as the paths of their assets,
    /// in `assets`, which made them.
    ///
    /// The entities spawned by a group are left out: the entity that includes the group is
    /// written, with its [`Include`], and spawns them again when the scene is loaded. The changes
    /// made to them since they were spawned are not saved, and a reference to one of them, from
    /// a component or a resource, is saved as none.
    ///
    /// # Errors
    ///
    /// Fails if a component or a resource fails to write itself, such as a handle whose index
    /// `assets` holds no asset at.
    ///
    /// # Panics
    ///
    /// Panics if a component or a resource writes or reads the state of a world while it writes
    /// itself, or if an `Assets` is already writing or reading its handles on the current thread.
    pub fn save(&self, world: &World, assets: &Assets) -> Result<String, SerialiseError> {
        let groups: HashSet<Entity> = self
            .instances()
            .flat_map(|instance| instance.entities[instance.own..].iter().copied())
            .collect();
        assets.writing(|| world.to_text_filtered(|entity| !groups.contains(&entity)))
    }

    fn instance(&self, id: SceneId) -> Option<&Instance> {
        let slot = self.slots.get(id.index as usize)?;
        (slot.generation == id.generation)
            .then_some(slot.instance.as_ref())
            .flatten()
    }

    fn instances(&self) -> impl Iterator<Item = &Instance> {
        self.slots.iter().filter_map(|slot| slot.instance.as_ref())
    }

    fn instances_mut(&mut self) -> impl Iterator<Item = &mut Instance> {
        self.slots
            .iter_mut()
            .filter_map(|slot| slot.instance.as_mut())
    }
}

/// Spawns `instance`, which is loading, if its files are loaded, or marks it failed if one of
/// them failed or if they include each other.
fn spawn_when_loaded(
    instance: &mut Instance,
    types: &TypeRegistry,
    world: &mut World,
    assets: &mut Assets,
) {
    let checked = check_files(instance.scene, assets, &mut instance.files);
    let spawned = checked.and_then(|loaded| {
        if !loaded {
            return Ok(false);
        }
        // Each file is spawned with a read of its own: if a group could not be read after the
        // scene was, the resources of the scene would already have replaced those of the world.
        for &file in &instance.files {
            check_readable(file, types, assets)?;
        }
        let mut spawner = Spawner {
            world: &mut *world,
            assets: &mut *assets,
            types,
            entities: &mut instance.entities,
        };
        let own = spawner.spawn(instance.scene, Vec3::ZERO);
        own.map(|own| {
            instance.own = own;
            true
        })
    });
    match spawned {
        Ok(true) => instance.status = Status::Spawned,
        Ok(false) => {}
        Err(error) => {
            fresnel_log::error!(
                "the scene `{}` failed to spawn: {error}",
                assets.path(instance.scene).display()
            );
            despawn_entities(world, instance);
            instance.status = Status::Failed(error);
        }
    }
}

/// Lists in `files` the scene `root` and every group it includes, directly or not, and returns
/// whether they are all loaded.
///
/// # Errors
///
/// Fails if one of them failed to load, or if a group includes itself, directly or not.
fn check_files(
    root: Handle<Scene>,
    assets: &mut Assets,
    files: &mut Vec<Handle<Scene>>,
) -> Result<bool, SceneError> {
    files.clear();
    let mut loaded = true;
    visit(root, assets, &mut Vec::new(), files, &mut loaded)?;
    Ok(loaded)
}

/// Visits the scene `file` and the groups it includes, depth first. `chain` holds the scenes that
/// include `file`, from the root, to find the groups that include themselves.
fn visit(
    file: Handle<Scene>,
    assets: &mut Assets,
    chain: &mut Vec<Handle<Scene>>,
    files: &mut Vec<Handle<Scene>>,
    loaded: &mut bool,
) -> Result<(), SceneError> {
    if let Some(start) = chain.iter().position(|&including| including == file) {
        let cycle: Vec<String> = chain[start..]
            .iter()
            .chain([&file])
            .map(|&scene| format!("`{}`", assets.path(scene).display()))
            .collect();
        return Err(SceneError::new(format_args!(
            "a group includes itself: {}",
            cycle.join(" includes ")
        )));
    }
    if files.contains(&file) {
        return Ok(());
    }
    files.push(file);
    match assets.state(file) {
        LoadState::Loading => {
            *loaded = false;
            return Ok(());
        }
        LoadState::Failed => {
            let error = assets.error(file).expect("a failed asset has an error");
            return Err(SceneError::new(format_args!(
                "`{}` failed to load: {error}",
                assets.path(file).display()
            )));
        }
        LoadState::Loaded => {}
    }
    chain.push(file);
    let count = loaded_scene(assets, file).includes().len();
    for position in 0..count {
        let path = loaded_scene(assets, file).includes()[position].clone();
        let group = assets.load::<Scene>(path);
        visit(group, assets, chain, files, loaded)?;
    }
    chain.pop();
    Ok(())
}

/// Reads the scene `file`, which is loaded, into a world of its own, to find out whether it
/// spawns.
///
/// # Errors
///
/// Fails if the scene does not hold the state of a world whose types are registered.
fn check_readable(
    file: Handle<Scene>,
    types: &TypeRegistry,
    assets: &mut Assets,
) -> Result<(), SceneError> {
    let text = loaded_scene(assets, file).text();
    assets
        .reading(|| World::new().read_text(&text, types))
        .map(drop)
        .map_err(|error| read_error(file, assets, &error))
}

/// The error of a scene `file` that could not be read.
fn read_error(file: Handle<Scene>, assets: &Assets, error: &SerialiseError) -> SceneError {
    SceneError::new(format_args!(
        "`{}` could not be read: {error}",
        assets.path(file).display()
    ))
}

/// The scene of `file`, which is loaded.
fn loaded_scene(assets: &Assets, file: Handle<Scene>) -> &Scene {
    assets.get(file).expect("the scene is loaded")
}

/// Spawns a scene whose files are all loaded, and its groups.
struct Spawner<'a> {
    world: &'a mut World,
    assets: &'a mut Assets,
    types: &'a TypeRegistry,
    /// Every entity spawned so far.
    entities: &'a mut Vec<Entity>,
}

impl Spawner<'_> {
    /// Spawns the scene `file`, with the position of each of its entities offset by `offset`, then
    /// the groups they include. Returns how many entities the scene itself spawned.
    ///
    /// # Errors
    ///
    /// Fails if the scene does not hold the state of a world whose types are registered.
    fn spawn(&mut self, file: Handle<Scene>, offset: Vec3) -> Result<usize, SceneError> {
        let text = loaded_scene(self.assets, file).text();
        let (world, types) = (&mut *self.world, self.types);
        let spawned = self
            .assets
            .reading(|| world.read_text(&text, types))
            .map_err(|error| read_error(file, self.assets, &error))?;
        self.entities.extend_from_slice(&spawned);
        if offset != Vec3::ZERO {
            for &entity in &spawned {
                if let Some(position) = self.world.get_mut::<Position>(entity) {
                    position.teleport(position.current + offset);
                }
            }
        }
        for &entity in &spawned {
            let Some(include) = self.world.get::<Include>(entity) else {
                continue;
            };
            let group = self.assets.load::<Scene>(include.path.as_str());
            // An entity without a position includes its group where the scene itself is placed.
            let group_offset = self
                .world
                .get::<Position>(entity)
                .map_or(offset, |position| position.current.0);
            self.spawn(group, group_offset)?;
        }
        Ok(spawned.len())
    }
}

/// Despawns the entities of `instance` that are still alive, and forgets them.
fn despawn_entities(world: &mut World, instance: &mut Instance) {
    for entity in instance.entities.drain(..) {
        world.despawn(entity);
    }
    instance.own = 0;
}
