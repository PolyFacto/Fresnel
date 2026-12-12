//! What the editor's tests share: a scene component, and a world holding a spawned scene.

use std::num::NonZeroUsize;

use fresnel_assets::{
    Asset, Assets, Handle, SaveProblem, Scene, SceneComponent, SceneLoadContext, SceneRegistry,
    SceneSaveContext, SceneSpawner, VirtualFileSystem, spawn_scenes,
};
use fresnel_ecs::{Component, Schedule, World};
use fresnel_jobs::JobSystem;

/// A component written as a number: `Height: 3`.
#[derive(Debug, PartialEq)]
pub(crate) struct Height(pub(crate) u32);
impl Component for Height {}

impl SceneComponent for Height {
    const NAME: &'static str = "Height";
    type Saved = u32;

    fn from_saved(saved: u32, _: &mut SceneLoadContext<'_>) -> Self {
        Self(saved)
    }

    fn to_saved(&self, _: &SceneSaveContext<'_>) -> Result<u32, SaveProblem> {
        Ok(self.0)
    }
}

/// A world holding the scene file `text` spawned, `register` adding its components to the registry, which knows
/// [`Height`] already.
pub(crate) fn scene_world(
    text: &str,
    register: impl FnOnce(&mut SceneRegistry),
) -> (World, Handle<Scene>) {
    let mut scenes = Assets::<Scene>::new();
    let scene = scenes.add(Scene::decode(text.as_bytes()).expect("the tests' scenes are scenes"));
    let mut spawner = SceneSpawner::new();
    spawner.spawn(scene);
    let mut registry = SceneRegistry::new();
    registry.register::<Height>();
    register(&mut registry);
    let mut world = World::new();
    world.insert_resource(scenes);
    world.insert_resource(spawner);
    world.insert_resource(registry);
    world.insert_resource(VirtualFileSystem::new());
    let mut schedule = Schedule::new();
    let stage = schedule.add_stage("test.scenes");
    schedule.add_system(&mut world, stage, "test.spawn_scenes", spawn_scenes);
    let jobs =
        JobSystem::with_worker_count(NonZeroUsize::MIN).expect("the test machine has threads");
    schedule
        .run(&mut world, &jobs)
        .expect("the scene's resources are there");
    (world, scene)
}
