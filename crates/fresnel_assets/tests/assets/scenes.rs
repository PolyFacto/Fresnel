//! Scenes: spawning a scene file's entities, saving them back, and (`dev` feature) updating them in place when the
//! file changes.

use std::thread;

use fresnel_assets::{
    Assets, Error, Handle, SaveProblem, Scene, SceneComponent, SceneLoadContext, SceneRegistry,
    SceneSaveContext, SceneSpawner, VirtualPath, despawn_scene, despawn_scene_entity, save_scene,
    spawn_scene_entity, spawn_scenes, update_assets,
};
use fresnel_ecs::{Component, Entity, Schedule, World};
use fresnel_jobs::JobSystem;
use serde::{Deserialize, Serialize};

use crate::common::{Content, Number, mount, path, pool};

/// Where the tests' scene lies in their content.
const SCENE: &str = "scenes/test.scene.ron";

/// Hit points, written `Health: 30`.
#[derive(Debug, PartialEq)]
struct Health(u32);
impl Component for Health {}

impl SceneComponent for Health {
    const NAME: &'static str = "Health";
    type Saved = u32;

    fn from_saved(saved: u32, _: &mut SceneLoadContext) -> Self {
        Self(saved)
    }

    fn to_saved(&self, _: &SceneSaveContext) -> Result<u32, SaveProblem> {
        Ok(self.0)
    }
}

/// A component naming an asset, and a field with a default value.
#[derive(Debug, PartialEq)]
struct Badge {
    number: Handle<Number>,
    label: String,
}
impl Component for Badge {}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedBadge {
    number: VirtualPath,
    #[serde(default)]
    label: String,
}

impl SceneComponent for Badge {
    const NAME: &'static str = "Badge";
    type Saved = SavedBadge;

    fn from_saved(saved: SavedBadge, context: &mut SceneLoadContext) -> Self {
        Self {
            number: context.load(&saved.number),
            label: saved.label,
        }
    }

    fn to_saved(&self, context: &SceneSaveContext) -> Result<SavedBadge, SaveProblem> {
        Ok(SavedBadge {
            number: context.path(self.number)?,
            label: self.label.clone(),
        })
    }
}

/// A component the game adds while it runs, which scenes do not know.
#[derive(Debug, PartialEq)]
struct Burning;
impl Component for Burning {}

/// A scene file as the engine writes it: entities by number, components by name.
const CANONICAL: &str = r#"(
    entities: {
        1: (
            Badge: (
                number: "numbers/seven.txt",
                label: "the first",
            ),
            Health: 30,
        ),
        2: (
            Badge: (
                number: "numbers/seven.txt",
            ),
        ),
        5: (),
    },
)
"#;

/// A world with the scene of a test spawned, its systems, and its content.
struct Game {
    world: World,
    schedule: Schedule,
    jobs: JobSystem,
    scene: Handle<Scene>,
}

impl Game {
    /// The scene at [`SCENE`] of `content`, asked for and spawned once loaded.
    fn new(content: &Content) -> Self {
        let files = mount(&[content]);
        let mut scenes = Assets::<Scene>::new();
        let scene = scenes.load(&files, &path(SCENE));
        let mut spawner = SceneSpawner::new();
        spawner.spawn(scene);
        let mut registry = SceneRegistry::new();
        registry.register::<Health>().register::<Badge>();
        let mut world = World::new();
        world.insert_resource(files);
        world.insert_resource(scenes);
        world.insert_resource(Assets::<Number>::new());
        world.insert_resource(spawner);
        world.insert_resource(registry);
        let mut schedule = Schedule::new();
        let stage = schedule.add_stage("test.assets");
        schedule.add_system(&mut world, stage, "test.scenes", update_assets::<Scene>);
        schedule.add_system(&mut world, stage, "test.numbers", update_assets::<Number>);
        schedule.add_system(&mut world, stage, "test.spawn_scenes", spawn_scenes);
        let mut game = Self {
            world,
            schedule,
            jobs: pool(2),
            scene,
        };
        game.settle();
        game
    }

    /// Runs frames until every load has finished and its result is applied.
    fn settle(&mut self) {
        loop {
            let was_pending = self.pending();
            self.schedule
                .run(&mut self.world, &self.jobs)
                .expect("the tests' systems have their resources");
            if !was_pending && !self.pending() {
                return;
            }
            thread::yield_now();
        }
    }

    fn pending(&self) -> bool {
        let scenes = self.world.resource::<Assets<Scene>>().expect("inserted");
        let numbers = self.world.resource::<Assets<Number>>().expect("inserted");
        scenes.pending() + numbers.pending() > 0
    }

    /// The entity numbered `id` of the scene file became.
    fn entity(&self, id: u32) -> Option<Entity> {
        self.world
            .resource::<SceneSpawner>()
            .expect("inserted")
            .entity(self.scene, id)
    }

    /// The entities the scenes spawned, in their order (`SceneSpawner::spawned`).
    fn spawned(&self) -> Vec<Entity> {
        self.world
            .resource::<SceneSpawner>()
            .expect("inserted")
            .spawned()
            .collect()
    }

    /// The `Health` of the entity numbered `id`.
    fn health(&self, id: u32) -> Option<&Health> {
        self.world.get::<Health>(self.entity(id)?)
    }

    fn save(&self) -> Result<String, Error> {
        save_scene(&self.world, self.scene)
    }

    /// Scans the content again after its files at `touched` changed: their assets reload at the next frames.
    #[cfg(feature = "dev")]
    fn refresh(&mut self, content: &Content, touched: &[&str]) {
        let touched: Vec<_> = touched.iter().map(|path| content.root.join(path)).collect();
        self.world
            .resource_mut::<fresnel_assets::VirtualFileSystem>()
            .expect("inserted")
            .refresh(&touched)
            .expect("test content can be scanned again");
        self.settle();
    }
}

/// Test content holding the scene `scene` and the number its badges name.
fn content(test: &str, scene: &str) -> Content {
    let content = Content::new(test, "base");
    content.file(SCENE, scene).file("numbers/seven.txt", "7");
    content
}

#[test]
fn a_scene_loaded_and_saved_again_is_unchanged() {
    let content = content("scene_round_trip", CANONICAL);
    let game = Game::new(&content);
    assert_eq!(game.world.len(), 3);
    assert_eq!(game.health(1), Some(&Health(30)));
    let badge = game
        .world
        .get::<Badge>(game.entity(2).expect("spawned"))
        .expect("entity 2 holds a badge");
    assert_eq!(badge.label, "", "a field left out takes its default");
    let numbers = game.world.resource::<Assets<Number>>().expect("inserted");
    assert_eq!(
        numbers.get(badge.number),
        Some(&Number(7)),
        "the asset loaded"
    );
    assert_eq!(game.save().expect("the scene can be saved"), CANONICAL);
}

#[test]
fn a_scene_is_saved_in_one_order_whatever_the_file_s() {
    let written = "// Written by hand.\nScene(entities: {\n    5: (),\n    2: (Badge: (number: \"numbers/seven.txt\")),\n    1: (Health: 30, Badge: (label: \"the first\", number: \"numbers/seven.txt\")),\n})\n";
    let content = content("scene_order", written);
    let game = Game::new(&content);
    assert_eq!(game.save().expect("the scene can be saved"), CANONICAL);
}

#[test]
fn a_scene_whose_components_cannot_all_be_read_spawns_no_entity() {
    let written = "(entities: {\n1: (Health: 30),\n2: (Healt: 3),\n3: (Health: \"full\"),\n})";
    let content = content("scene_all_or_nothing", written);
    let game = Game::new(&content);
    assert!(game.world.is_empty());
    assert_eq!(game.entity(1), None);
    assert_eq!(
        game.save().expect("a scene that spawned nothing saves"),
        "(\n    entities: {},\n)\n"
    );
}

#[test]
fn saving_leaves_out_despawned_entities_and_the_game_s_own_components() {
    let mut game = Game::new(&content("scene_save_world", CANONICAL));
    let first = game.entity(1).expect("spawned");
    game.world.insert(first, Burning).expect("alive");
    game.world
        .despawn(game.entity(2).expect("spawned"))
        .expect("alive");
    game.world.get_mut::<Health>(first).expect("has health").0 = 12;
    let saved = game.save().expect("the scene can be saved");
    assert_eq!(
        saved,
        CANONICAL
            .replace("Health: 30", "Health: 12")
            .replace(
                "        2: (\n            Badge: (\n                number: \"numbers/seven.txt\",\n            ),\n        ),\n",
                ""
            )
    );
}

#[test]
fn saving_needs_a_file_for_every_asset() {
    let mut game = Game::new(&content("scene_save_asset_in_code", CANONICAL));
    let made_in_code = game
        .world
        .resource_mut::<Assets<Number>>()
        .expect("inserted")
        .add(Number(3));
    let second = game.entity(2).expect("spawned");
    game.world
        .get_mut::<Badge>(second)
        .expect("has a badge")
        .number = made_in_code;
    match game.save() {
        Err(Error::SaveScene {
            entity: 2,
            component: "Badge",
            problem: SaveProblem::AssetWithoutPath { asset: "Number" },
        }) => {}
        other => panic!("expected the badge's asset to be refused, got {other:?}"),
    }

    let other = Handle::<Scene>::from_index(1);
    assert!(matches!(
        save_scene(&game.world, other),
        Err(Error::SceneNotSpawned { scene }) if scene == other
    ));
}

#[test]
fn spawned_entities_come_in_the_order_of_their_numbers() {
    let game = Game::new(&content("scene_spawned_order", CANONICAL));
    let numbered: Vec<Entity> = [1, 2, 5]
        .map(|id| game.entity(id).expect("spawned"))
        .to_vec();
    assert_eq!(game.spawned(), numbered);
    let spawner = game.world.resource::<SceneSpawner>().expect("inserted");
    let ids: Vec<u32> = spawner.numbered(game.scene).map(|(id, _)| id).collect();
    assert_eq!(ids, [1, 2, 5]);
    let other = Handle::<Scene>::from_index(1);
    assert_eq!(spawner.numbered(other).count(), 0, "never spawned");
}

#[test]
fn a_scene_asked_for_twice_is_spawned_once() {
    let mut game = Game::new(&content("scene_spawned_once", CANONICAL));
    let scene = game.scene;
    game.world
        .resource_mut::<SceneSpawner>()
        .expect("inserted")
        .spawn(scene);
    game.settle();
    assert_eq!(game.world.len(), 3);
}

#[test]
fn a_despawned_scene_leaves_the_world_and_can_be_spawned_again() {
    let mut game = Game::new(&content("scene_despawned", CANONICAL));
    let scene = game.scene;
    despawn_scene(&mut game.world, scene);
    assert!(game.world.is_empty());
    assert_eq!(game.entity(1), None, "the spawner forgot it");
    assert!(matches!(game.save(), Err(Error::SceneNotSpawned { .. })));
    despawn_scene(&mut game.world, scene);
    game.world
        .resource_mut::<SceneSpawner>()
        .expect("inserted")
        .spawn(scene);
    game.settle();
    assert_eq!(game.world.len(), 3, "spawned again from its file");
}

#[test]
fn entities_added_and_removed_by_number_never_share_a_number() {
    let mut game = Game::new(&content("scene_entities_by_number", CANONICAL));
    let scene = game.scene;
    let first_unused = |game: &Game| {
        game.world
            .resource::<SceneSpawner>()
            .expect("inserted")
            .first_unused(scene)
    };
    assert_eq!(first_unused(&game), Some(6), "after the file's last entity");
    let added = spawn_scene_entity(&mut game.world, scene, 6).expect("a number not held");
    game.world.insert(added, Health(9)).expect("alive");
    assert_eq!(game.entity(6), Some(added));
    assert_eq!(first_unused(&game), Some(7));
    assert_eq!(
        spawn_scene_entity(&mut game.world, scene, 1),
        None,
        "held by a live entity"
    );
    assert!(despawn_scene_entity(&mut game.world, scene, 6));
    assert!(despawn_scene_entity(&mut game.world, scene, 5));
    assert!(!despawn_scene_entity(&mut game.world, scene, 5), "gone");
    assert_eq!(first_unused(&game), Some(7), "numbers are never reused");

    let saved = game.save().expect("the scene can be saved");
    assert!(
        saved.ends_with("    },\n    next_entity: 7,\n)\n"),
        "{saved}"
    );
    let reopened = Game::new(&content("scene_entities_next_number", &saved));
    assert_eq!(first_unused(&reopened), Some(7));
    assert_eq!(reopened.save().expect("saved"), saved, "unchanged");
    let other = Handle::<Scene>::from_index(1);
    assert_eq!(
        spawn_scene_entity(&mut game.world, other, 1),
        None,
        "never spawned"
    );
}

#[cfg(feature = "dev")]
mod hot_reload {
    use fresnel_assets::LoadState;

    use super::*;

    #[test]
    fn a_reloaded_scene_updates_its_entities_in_place_by_number() {
        let content = content("scene_reload", CANONICAL);
        let mut game = Game::new(&content);
        let (first, second) = (
            game.entity(1).expect("spawned"),
            game.entity(2).expect("spawned"),
        );
        let fifth = game.entity(5).expect("spawned");
        game.world.insert(first, Burning).expect("alive");

        content.file(
            SCENE,
            "(entities: {\n1: (Health: 40),\n0: (Health: 1),\n2: (Health: 2),\n8: (Health: 8),\n})",
        );
        game.refresh(&content, &[SCENE]);
        assert_eq!(game.entity(1), Some(first), "kept");
        assert_eq!(game.entity(2), Some(second), "kept");
        assert_eq!(game.health(1), Some(&Health(40)), "updated");
        assert_eq!(
            game.world.get::<Badge>(first),
            None,
            "no longer in the file"
        );
        assert_eq!(
            game.world.get::<Burning>(first),
            Some(&Burning),
            "not the scene's"
        );
        assert_eq!(game.health(2), Some(&Health(2)), "added");
        assert_eq!(
            game.world.get::<Badge>(second),
            None,
            "no longer in the file"
        );
        assert!(!game.world.is_alive(fifth), "no longer in the file");
        assert_eq!(game.entity(5), None);
        assert_eq!(game.health(8), Some(&Health(8)), "spawned");
        assert_eq!(game.world.len(), 4);
        // Spawned last, the new entities still come in the order of their numbers.
        let numbered: Vec<Entity> = [0, 1, 2, 8]
            .map(|id| game.entity(id).expect("spawned"))
            .to_vec();
        assert_eq!(game.spawned(), numbered);
    }

    #[test]
    fn a_reload_that_cannot_be_read_leaves_the_entities_as_they_were() {
        let content = content("scene_reload_invalid", CANONICAL);
        let mut game = Game::new(&content);
        let first = game.entity(1).expect("spawned");

        content.file(SCENE, "(entities: {\n1: (Health: 40),\n9: (Healt: 9),\n})");
        game.refresh(&content, &[SCENE]);
        assert_eq!(game.save().expect("the scene can be saved"), CANONICAL);
        content.file(SCENE, "(entities: {1: (Health: 40)");
        game.refresh(&content, &[SCENE]);
        assert_eq!(game.save().expect("the scene can be saved"), CANONICAL);

        content.file(SCENE, "(entities: {1: (Health: 40)})");
        game.refresh(&content, &[SCENE]);
        assert_eq!(game.entity(1), Some(first));
        assert_eq!(game.health(1), Some(&Health(40)));
        assert_eq!(game.world.len(), 1);
    }

    #[test]
    fn a_scene_that_could_not_spawn_spawns_once_its_file_is_fixed() {
        let content = content("scene_fixed", "(entities: {1: (Healt: 30)})");
        let mut game = Game::new(&content);
        assert!(game.world.is_empty(), "an unknown component");

        content.file(SCENE, "(entities: {1: (Health: 30)");
        game.refresh(&content, &[SCENE]);
        let scenes = game.world.resource::<Assets<Scene>>().expect("inserted");
        assert_eq!(
            scenes.state(game.scene),
            Some(LoadState::Ready),
            "the previous version"
        );
        assert!(game.world.is_empty(), "not RON");

        content.file(SCENE, "(entities: {1: (Health: 30)})");
        game.refresh(&content, &[SCENE]);
        assert_eq!(game.health(1), Some(&Health(30)));
    }

    #[test]
    fn a_scene_whose_file_failed_to_load_spawns_once_it_loads() {
        let content = content("scene_failed_load", "(entities: {1: (Health: 30)");
        let mut game = Game::new(&content);
        let scenes = game.world.resource::<Assets<Scene>>().expect("inserted");
        assert_eq!(scenes.state(game.scene), Some(LoadState::Failed));

        content.file(SCENE, "(entities: {1: (Health: 30)})");
        game.refresh(&content, &[SCENE]);
        assert_eq!(game.health(1), Some(&Health(30)));
    }
}
