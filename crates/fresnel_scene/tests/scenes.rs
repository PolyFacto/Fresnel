//! Tests of the scenes: loading and spawning them, their groups, the handles of assets they hold,
//! despawning and saving them, and spawning them again when their files change, with the
//! `hot_reload` feature.

use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use fresnel_assets::{AssetConfig, Assets, Handle, Image};
use fresnel_ecs::{Component, Entity, Resource, SerialiseMode, TypeRegistry, World};
use fresnel_jobs::{JobConfig, JobSystem};
use fresnel_math::{Vec3, WorldPos};
use fresnel_scene::{Include, Scene, SceneId, SceneLoader, SceneState, Scenes};
use fresnel_spatial::Position;
use serde::{Deserialize, Serialize};
use tempfile::TempDir;

/// How long a test waits for a scene before it fails.
const TIMEOUT: Duration = Duration::from_secs(10);
/// How long a test sleeps between two frames.
const FRAME: Duration = Duration::from_millis(1);

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
struct Health(u32);
impl Component for Health {
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("health");
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
struct Target(Entity);
impl Component for Target {
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("target");
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
struct Picture(Handle<Image>);
impl Component for Picture {
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("picture");
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
struct Ambient(f32);
impl Resource for Ambient {
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("ambient");
}

fn types() -> TypeRegistry {
    let mut types = TypeRegistry::new();
    types
        .register_component::<Health>()
        .register_component::<Target>()
        .register_component::<Picture>()
        .register_resource::<Ambient>();
    types
}

/// A tree: two entities, one of them at the origin of the group.
const TREE: &str = r#"(
    entities: {
        0: {
            "health": (1),
            "position": (0.0, 0.0, 0.0),
        },
        1: {
            "position": (1.0, 0.0, 0.0),
            "target": (Some(0)),
        },
    },
)"#;

/// A level: an entity of its own, and the tree included three times.
const FOREST: &str = r#"(
    resources: {
        "ambient": (0.5),
    },
    entities: {
        0: {
            "health": (10),
        },
        1: {
            "include": "groups/tree.scene",
            "position": (10.0, 0.0, 0.0),
        },
        2: {
            "include": "groups/tree.scene",
            "position": (0.0, 5.0, 2.0),
        },
        3: {
            "include": "groups/tree.scene",
        },
    },
)"#;

/// A folder of scenes, removed when the test ends, a world, and the assets and the scenes that
/// spawn into it.
struct Fixture {
    folder: TempDir,
    assets: Assets,
    scenes: Scenes,
    world: World,
}

impl Fixture {
    /// Writes `files`, then starts the assets, so that the hot reload, when on, does not see them
    /// written.
    fn new(files: &[(&str, &str)], hot_reload: bool) -> Self {
        let folder = tempfile::tempdir().unwrap();
        for (path, text) in files {
            write(folder.path(), path, text);
        }
        let jobs = Arc::new(JobSystem::new(JobConfig { worker_count: 1 }).unwrap());
        let mut config = AssetConfig::new(folder.path());
        config.hot_reload = hot_reload;
        let mut assets = Assets::new(jobs, config).unwrap();
        assets.register_loader(SceneLoader);
        Self {
            folder,
            assets,
            scenes: Scenes::new(types()),
            world: World::new(),
        }
    }

    fn write(&self, path: &str, text: &str) {
        write(self.folder.path(), path, text);
    }

    fn spawn(&mut self, path: &str) -> SceneId {
        let scene = self.assets.load::<Scene>(path);
        self.scenes.spawn(scene)
    }

    fn frame(&mut self) {
        self.assets.update();
        self.scenes.update(&mut self.world, &mut self.assets);
    }

    /// Runs frames until `done` holds.
    fn wait_until(&mut self, mut done: impl FnMut(&Self) -> bool) {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            self.frame();
            if done(self) {
                return;
            }
            assert!(Instant::now() < deadline, "the scene did not get there");
            thread::sleep(FRAME);
        }
    }

    /// Runs frames until the scene `id` is no longer loading, and returns its state.
    fn wait(&mut self, id: SceneId) -> SceneState {
        self.wait_until(|fixture| fixture.scenes.state(id) != Some(SceneState::Loading));
        self.scenes.state(id).unwrap()
    }

    fn position(&self, entity: Entity) -> Option<Vec3> {
        self.world
            .get::<Position>(entity)
            .map(|position| position.current.0)
    }
}

fn write(folder: &Path, path: &str, text: &str) {
    let path = folder.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn a_scene_spawns_its_entities_and_resources() {
    let level = r#"(
        resources: {
            "ambient": (0.25),
        },
        entities: {
            4: {
                "health": (3),
                "target": (Some(7)),
            },
            7: {
                "position": (1.0, 2.0, 3.0),
            },
        },
    )"#;
    let mut fixture = Fixture::new(&[("level.scene", level)], false);
    let id = fixture.spawn("level.scene");
    assert_eq!(fixture.scenes.state(id), Some(SceneState::Loading));
    assert_eq!(fixture.scenes.entities(id), []);

    assert_eq!(fixture.wait(id), SceneState::Spawned);
    let [a, b] = fixture.scenes.entities(id)[..] else {
        panic!("two entities");
    };
    assert_eq!(fixture.world.len(), 2);
    assert_eq!(fixture.world.get::<Health>(a), Some(&Health(3)));
    assert_eq!(fixture.world.get::<Target>(a), Some(&Target(b)));
    assert_eq!(fixture.position(b), Some(Vec3::new(1.0, 2.0, 3.0)));
    assert_eq!(fixture.world.resource::<Ambient>(), Some(&Ambient(0.25)));
    assert!(fixture.scenes.error(id).is_none());
}

#[test]
fn a_group_is_spawned_where_each_entity_includes_it() {
    let mut fixture = Fixture::new(
        &[("forest.scene", FOREST), ("groups/tree.scene", TREE)],
        false,
    );
    let id = fixture.spawn("forest.scene");
    assert_eq!(fixture.wait(id), SceneState::Spawned);

    let entities = fixture.scenes.entities(id).to_vec();
    assert_eq!(entities.len(), 4 + 3 * 2, "the scene, then three trees");
    assert_eq!(fixture.world.len(), entities.len());
    let [_, first, second, third] = entities[..4] else {
        unreachable!()
    };
    assert_eq!(
        fixture.world.get::<Include>(first),
        Some(&Include::new("groups/tree.scene")),
        "the entity that includes a group stays"
    );
    assert_eq!(
        fixture.world.get::<Include>(third).unwrap().path,
        "groups/tree.scene"
    );
    assert_eq!(fixture.position(second), Some(Vec3::new(0.0, 5.0, 2.0)));

    let trees: Vec<_> = entities[4..].chunks(2).collect();
    let origins = [
        Vec3::new(10.0, 0.0, 0.0),
        Vec3::new(0.0, 5.0, 2.0),
        Vec3::ZERO,
    ];
    for (tree, origin) in trees.iter().zip(origins) {
        let [trunk, leaves] = tree[..] else {
            unreachable!()
        };
        assert_eq!(fixture.position(trunk), Some(origin));
        assert_eq!(fixture.position(leaves), Some(origin + Vec3::X));
        assert_eq!(
            fixture.world.get::<Position>(leaves).unwrap().previous().0,
            origin + Vec3::X,
            "an entity of a group is placed, not moved"
        );
        assert_eq!(fixture.world.get::<Health>(trunk), Some(&Health(1)));
        assert_eq!(
            fixture.world.get::<Target>(leaves),
            Some(&Target(trunk)),
            "a reference names the entity of the same tree"
        );
    }
}

#[test]
fn groups_include_groups() {
    let mut fixture = Fixture::new(
        &[
            (
                "a.scene",
                r#"(entities: { 0: { "include": "b.scene", "position": (1.0, 0.0, 0.0) } })"#,
            ),
            (
                "b.scene",
                r#"(entities: { 0: { "include": "c.scene", "position": (0.0, 1.0, 0.0) } })"#,
            ),
            (
                "c.scene",
                r#"(entities: { 0: { "position": (0.0, 0.0, 1.0) }, 1: { "health": (2) } })"#,
            ),
        ],
        false,
    );
    let id = fixture.spawn("a.scene");
    assert_eq!(fixture.wait(id), SceneState::Spawned);
    let entities = fixture.scenes.entities(id).to_vec();
    assert_eq!(entities.len(), 4);
    assert_eq!(
        fixture.position(entities[1]),
        Some(Vec3::new(1.0, 1.0, 0.0))
    );
    assert_eq!(
        fixture.position(entities[2]),
        Some(Vec3::new(1.0, 1.0, 1.0))
    );
    assert_eq!(fixture.world.get::<Health>(entities[3]), Some(&Health(2)));
}

#[test]
fn a_group_that_includes_itself_fails() {
    let mut fixture = Fixture::new(
        &[
            ("a.scene", r#"(entities: { 0: { "include": "b.scene" } })"#),
            ("b.scene", r#"(entities: { 0: { "include": "a.scene" } })"#),
        ],
        false,
    );
    let id = fixture.spawn("a.scene");
    assert_eq!(fixture.wait(id), SceneState::Failed);
    let error = fixture.scenes.error(id).unwrap().to_string();
    assert!(
        error.contains("`a.scene` includes `b.scene` includes `a.scene`"),
        "{error}"
    );
    assert!(fixture.world.is_empty());
}

#[test]
fn a_scene_whose_group_is_missing_fails() {
    let mut fixture = Fixture::new(
        &[(
            "level.scene",
            r#"(entities: { 0: { "include": "missing.scene" } })"#,
        )],
        false,
    );
    let id = fixture.spawn("level.scene");
    assert_eq!(fixture.wait(id), SceneState::Failed);
    let error = fixture.scenes.error(id).unwrap().to_string();
    assert!(error.contains("`missing.scene` failed to load"), "{error}");
    assert!(fixture.world.is_empty());
}

#[test]
fn a_group_that_cannot_be_read_spawns_nothing() {
    let mut fixture = Fixture::new(
        &[
            ("forest.scene", FOREST),
            (
                "groups/tree.scene",
                r#"(entities: { 0: { "health": (1) }, 1: { "mana": (5) } })"#,
            ),
        ],
        false,
    );
    let outside = fixture.world.spawn(Health(99));
    fixture.world.insert_resource(Ambient(9.0));
    let id = fixture.spawn("forest.scene");
    assert_eq!(fixture.wait(id), SceneState::Failed);
    assert_eq!(
        fixture.world.resource::<Ambient>(),
        Some(&Ambient(9.0)),
        "the resources of the scene, read before its group, are not spawned"
    );
    let error = fixture.scenes.error(id).unwrap().to_string();
    assert!(
        error.contains("`groups/tree.scene` could not be read"),
        "{error}"
    );
    assert!(error.contains("mana"), "{error}");
    assert_eq!(fixture.world.len(), 1, "nothing of the scene is spawned");
    assert!(fixture.world.contains(outside));
    assert_eq!(fixture.scenes.entities(id), []);
}

#[test]
fn a_scene_with_a_syntax_error_fails_and_says_where() {
    let mut fixture = Fixture::new(
        &[(
            "level.scene",
            "(\n    entities: {\n        0: { \"health\" (1) },\n    },\n)",
        )],
        false,
    );
    let id = fixture.spawn("level.scene");
    assert_eq!(fixture.wait(id), SceneState::Failed);
    let error = fixture.scenes.error(id).unwrap().to_string();
    assert!(error.contains("`level.scene` failed to load"), "{error}");
    assert!(error.contains("3:"), "the line of the mistake: {error}");
}

#[test]
fn despawning_a_scene_despawns_every_entity_it_spawned() {
    let mut fixture = Fixture::new(
        &[("forest.scene", FOREST), ("groups/tree.scene", TREE)],
        false,
    );
    let outside = fixture.world.spawn(Health(99));
    let id = fixture.spawn("forest.scene");
    let other = fixture.spawn("forest.scene");
    assert_eq!(fixture.wait(id), SceneState::Spawned);
    assert_eq!(fixture.wait(other), SceneState::Spawned);
    assert_eq!(fixture.world.len(), 1 + 2 * 10);

    let gone = fixture.scenes.entities(id)[5];
    fixture.world.despawn(gone);
    assert!(fixture.scenes.despawn(&mut fixture.world, id));
    assert_eq!(fixture.world.len(), 1 + 10, "the other scene stays");
    assert!(fixture.world.contains(outside));
    assert_eq!(fixture.scenes.state(id), None);
    assert_eq!(fixture.scenes.entities(id), []);
    assert!(!fixture.scenes.despawn(&mut fixture.world, id));

    // A new scene reuses the index, and the old identifier stays harmless.
    let reused = fixture.spawn("forest.scene");
    assert_eq!(fixture.scenes.state(id), None);
    assert_eq!(fixture.wait(reused), SceneState::Spawned);
    assert!(!fixture.scenes.despawn(&mut fixture.world, id));
    assert_eq!(fixture.world.len(), 1 + 2 * 10);
}

#[test]
fn a_scene_despawned_while_loading_never_spawns() {
    let mut fixture = Fixture::new(
        &[("forest.scene", FOREST), ("groups/tree.scene", TREE)],
        false,
    );
    let id = fixture.spawn("forest.scene");
    assert!(fixture.scenes.despawn(&mut fixture.world, id));
    let other = fixture.spawn("groups/tree.scene");
    assert_eq!(fixture.wait(other), SceneState::Spawned);
    fixture.frame();
    assert_eq!(fixture.world.len(), 2, "the tree only");
}

#[test]
fn a_saved_scene_loads_back_with_its_groups() {
    let mut fixture = Fixture::new(
        &[("forest.scene", FOREST), ("groups/tree.scene", TREE)],
        false,
    );
    let id = fixture.spawn("forest.scene");
    assert_eq!(fixture.wait(id), SceneState::Spawned);
    let entities = fixture.scenes.entities(id).to_vec();
    // A change to an entity of the scene is saved, a change to an entity of a group is not.
    fixture.world.insert(entities[0], Health(11));
    fixture
        .world
        .get_mut::<Position>(entities[4])
        .unwrap()
        .current = WorldPos::new(0.0, 0.0, 9.0);
    fixture.world.spawn(Health(5));

    let text = fixture
        .scenes
        .save(&fixture.world, &fixture.assets)
        .unwrap();
    assert!(
        text.contains(r#""include": "groups/tree.scene","#),
        "{text}"
    );
    assert!(text.contains(r#""ambient": (0.5)"#), "{text}");
    fixture.write("saved.scene", &text);

    // Into a new world, through new scenes.
    fixture.world = World::new();
    fixture.scenes = Scenes::new(types());
    let saved = fixture.spawn("saved.scene");
    assert_eq!(fixture.wait(saved), SceneState::Spawned);
    let read = fixture.scenes.entities(saved).to_vec();
    assert_eq!(
        read.len(),
        5 + 3 * 2,
        "the scene, the entity spawned by code, three trees"
    );
    let healths: Vec<_> = read[..5]
        .iter()
        .filter_map(|&entity| fixture.world.get::<Health>(entity).copied())
        .collect();
    assert_eq!(healths, [Health(11), Health(5)]);
    assert_eq!(
        fixture.position(read[5]),
        Some(Vec3::new(10.0, 0.0, 0.0)),
        "the group spawns from its own file"
    );
    assert_eq!(fixture.world.len(), read.len());
}

#[test]
fn handles_load_their_assets_and_are_saved_as_their_paths() {
    let sign = r#"(entities: { 0: { "picture": ("images/sign.png") } })"#;
    let village = r#"(
        entities: {
            0: { "picture": ("images/well.png") },
            1: { "include": "groups/sign.scene" },
        },
    )"#;
    let mut fixture = Fixture::new(
        &[("village.scene", village), ("groups/sign.scene", sign)],
        false,
    );
    let id = fixture.spawn("village.scene");
    assert_eq!(fixture.wait(id), SceneState::Spawned);

    let pictures: Vec<Picture> = fixture
        .scenes
        .entities(id)
        .iter()
        .filter_map(|&entity| fixture.world.get::<Picture>(entity).copied())
        .collect();
    let well = fixture.assets.load::<Image>("images/well.png");
    let sign = fixture.assets.load::<Image>("images/sign.png");
    assert_eq!(pictures, [Picture(well), Picture(sign)], "the groups too");

    let text = fixture
        .scenes
        .save(&fixture.world, &fixture.assets)
        .unwrap();
    assert!(text.contains(r#""picture": ("images/well.png")"#), "{text}");
    assert!(!text.contains("sign.png"), "the group is left out: {text}");
}

#[test]
#[cfg(feature = "hot_reload")]
fn a_scene_spawns_again_when_its_group_changes() {
    let mut fixture = Fixture::new(
        &[("forest.scene", FOREST), ("groups/tree.scene", TREE)],
        true,
    );
    let id = fixture.spawn("forest.scene");
    assert_eq!(fixture.wait(id), SceneState::Spawned);
    let before = fixture.scenes.entities(id).to_vec();

    fixture.write("groups/tree.scene", &TREE.replace("(1)", "(7)"));
    fixture.wait_until(|fixture| {
        let entities = fixture.scenes.entities(id);
        entities.len() == before.len()
            && fixture.world.get::<Health>(entities[4]) == Some(&Health(7))
    });
    assert_eq!(fixture.scenes.state(id), Some(SceneState::Spawned));
    assert!(
        before.iter().all(|&entity| !fixture.world.contains(entity)),
        "the previous entities are despawned"
    );
    assert_eq!(fixture.world.len(), before.len());
}

#[test]
#[cfg(feature = "hot_reload")]
fn a_failed_scene_spawns_once_its_file_is_fixed() {
    let mut fixture = Fixture::new(
        &[(
            "level.scene",
            r#"(entities: { 0: { "include": "group.scene" } })"#,
        )],
        true,
    );
    let id = fixture.spawn("level.scene");
    assert_eq!(fixture.wait(id), SceneState::Failed);

    fixture.write("group.scene", TREE);
    fixture.wait_until(|fixture| fixture.scenes.state(id) == Some(SceneState::Spawned));
    assert_eq!(fixture.world.len(), 3);
    assert!(fixture.scenes.error(id).is_none());
}
