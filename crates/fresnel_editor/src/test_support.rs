//! What the editor's tests share: a scene component, a world holding a spawned scene, and content in a real
//! directory.

use std::fs;
use std::num::NonZeroUsize;
use std::path::PathBuf;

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

/// Content in a directory of its own under the system's temporary directory, emptied when made.
pub(crate) struct TestContent {
    pub(crate) root: PathBuf,
}

impl TestContent {
    /// The content of the test `test`: each test its own, so that tests run in parallel.
    pub(crate) fn new(test: &str) -> Self {
        let root = std::env::temp_dir().join("fresnel_editor_tests").join(test);
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("a temporary directory");
        Self { root }
    }

    /// Writes `text` to the file at `path`, `/`-separated, making its directories.
    pub(crate) fn file(&self, path: &str, text: &str) -> &Self {
        let physical = self.root.join(path);
        let directory = physical.parent().expect("a file lies in a directory");
        fs::create_dir_all(directory).expect("a temporary directory");
        fs::write(physical, text).expect("written");
        self
    }

    /// The text of the file at `path`, `/`-separated.
    pub(crate) fn read(&self, path: &str) -> String {
        fs::read_to_string(self.root.join(path)).expect("a file of the test")
    }

    /// The content mounted as the only layer of a virtual file system.
    pub(crate) fn mount(&self) -> VirtualFileSystem {
        let mut files = VirtualFileSystem::new();
        files.mount_directory("test", &self.root).expect("mounted");
        files
    }
}
