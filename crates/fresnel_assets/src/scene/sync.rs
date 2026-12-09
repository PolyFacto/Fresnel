//! Keeping a scene's entities in step with its file: spawning them the first time, and updating them in place,
//! by number, when the file changes.

use std::collections::BTreeMap;

use fresnel_ecs::{Entity, World};

use super::registry::{Registration, SavedValue, SceneRegistry};
use super::{Scene, SceneEntity, SceneProblem};
use crate::VirtualFileSystem;
use crate::ron_syntax;

/// What a sync changed in the world.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct SyncCounts {
    pub(super) spawned: usize,
    pub(super) updated: usize,
    pub(super) despawned: usize,
}

/// An entity of the file, with its components read, ready to be applied.
struct ReadEntity<'r> {
    id: u32,
    components: Vec<(&'r Registration, SavedValue)>,
}

/// Makes the world hold the entities of `scene`, whose entities so far are `entities` (by number, empty the first
/// time), all or nothing.
///
/// Every component of the file is read first: if any cannot be, the world is left as it was, and every problem is
/// returned. Otherwise the entities the file no longer holds are despawned; those it holds keep their [`Entity`],
/// or are spawned if they have none or it was despawned; each then holds the registered components the file gives
/// it, and none of the others. Components that are not registered are left as they are.
pub(super) fn sync(
    world: &mut World,
    registry: &SceneRegistry,
    files: &VirtualFileSystem,
    scene: &Scene,
    entities: &mut BTreeMap<u32, Entity>,
) -> Result<SyncCounts, Vec<SceneProblem>> {
    let read = read_components(registry, scene)?;
    let mut counts = SyncCounts::default();
    entities.retain(|id, entity| {
        let is_kept = read.binary_search_by_key(id, |read| read.id).is_ok();
        if !is_kept && world.despawn(*entity).is_ok() {
            counts.despawned += 1;
        }
        is_kept
    });
    for ReadEntity { id, components } in read {
        let entity = match entities.get(&id) {
            Some(&entity) if world.is_alive(entity) => {
                for registration in registry.iter() {
                    if !components
                        .iter()
                        .any(|(read, _)| read.name == registration.name)
                    {
                        (registration.remove)(world, entity);
                    }
                }
                counts.updated += 1;
                entity
            }
            _ => {
                let entity = world.spawn(());
                entities.insert(id, entity);
                counts.spawned += 1;
                entity
            }
        };
        for (registration, saved) in components {
            (registration.insert)(saved, world, files, entity);
        }
    }
    Ok(counts)
}

/// Reads every component of `scene` through `registry`, its entities in increasing order; returns every problem
/// met if any.
fn read_components<'r>(
    registry: &'r SceneRegistry,
    scene: &Scene,
) -> Result<Vec<ReadEntity<'r>>, Vec<SceneProblem>> {
    let mut read = Vec::with_capacity(scene.entities.len());
    let mut problems = Vec::new();
    for SceneEntity { id, components } in scene.entities.iter() {
        let mut entity = ReadEntity {
            id: *id,
            components: Vec::with_capacity(components.len()),
        };
        for source in components {
            let Some(registration) = registry.get(&source.name) else {
                problems.push(SceneProblem::UnknownComponent {
                    entity: *id,
                    component: source.name.clone(),
                    line: source.at.line,
                    column: source.at.column,
                    known: registry.names(),
                });
                continue;
            };
            match (registration.read)(&source.ron) {
                Ok(saved) => entity.components.push((registration, saved)),
                Err(error) => {
                    let (line, column, message) = ron_syntax::locate_from(&error, source.at);
                    problems.push(SceneProblem::InvalidComponent {
                        entity: *id,
                        component: source.name.clone(),
                        line,
                        column,
                        message,
                    });
                }
            }
        }
        read.push(entity);
    }
    if problems.is_empty() {
        Ok(read)
    } else {
        Err(problems)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Asset, SaveProblem, SceneComponent, SceneLoadContext, SceneSaveContext};

    #[derive(Debug, PartialEq)]
    struct Health(u32);
    impl fresnel_ecs::Component for Health {}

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

    /// Syncs the scene file `text` into `world`, whose scene entities are `entities`.
    fn sync_text(
        world: &mut World,
        entities: &mut BTreeMap<u32, Entity>,
        text: &str,
    ) -> Result<SyncCounts, Vec<SceneProblem>> {
        let mut registry = SceneRegistry::new();
        registry.register::<Health>();
        let scene = Scene::decode(text.as_bytes()).expect("the tests' scenes are RON");
        sync(
            world,
            &registry,
            &VirtualFileSystem::new(),
            &scene,
            entities,
        )
    }

    #[test]
    fn every_component_that_cannot_be_read_is_reported_at_its_place() {
        let mut world = World::new();
        let mut entities = BTreeMap::new();
        let text = "(entities: {\n  1: (Health: 3),\n  2: (Healt: 3),\n  3: (\n    Health: \"full\",\n  ),\n})";
        let problems = sync_text(&mut world, &mut entities, text).unwrap_err();
        assert_eq!(
            problems,
            [
                SceneProblem::UnknownComponent {
                    entity: 2,
                    component: "Healt".to_owned(),
                    line: 3,
                    column: 14,
                    known: vec!["Health"],
                },
                SceneProblem::InvalidComponent {
                    entity: 3,
                    component: "Health".to_owned(),
                    line: 5,
                    column: 13,
                    message: "Expected integer".to_owned(),
                },
            ]
        );
        assert_eq!(
            problems[0].to_string(),
            "line 3, column 14: entity 2: no component is named `Healt` (scene components: Health)"
        );
        assert!(world.is_empty(), "nothing spawned");
        assert!(entities.is_empty());
    }

    #[test]
    fn entities_spawn_in_increasing_order_then_update_by_number() {
        let mut world = World::new();
        let mut entities = BTreeMap::new();
        let counts = sync_text(
            &mut world,
            &mut entities,
            "(entities: {9: (), 4: (Health: 4)})",
        );
        assert_eq!(
            counts,
            Ok(SyncCounts {
                spawned: 2,
                updated: 0,
                despawned: 0
            })
        );
        assert!(entities[&4] < entities[&9], "spawned in increasing order");
        let fourth = entities[&4];

        let counts = sync_text(&mut world, &mut entities, "(entities: {4: (), 6: ()})");
        assert_eq!(
            counts,
            Ok(SyncCounts {
                spawned: 1,
                updated: 1,
                despawned: 1
            })
        );
        assert_eq!(entities[&4], fourth);
        assert_eq!(world.get::<Health>(fourth), None);
    }

    #[test]
    fn an_entity_the_game_despawned_spawns_again() {
        let mut world = World::new();
        let mut entities = BTreeMap::new();
        sync_text(&mut world, &mut entities, "(entities: {1: (Health: 1)})").unwrap();
        let first = entities[&1];
        world.despawn(first).unwrap();
        let counts = sync_text(&mut world, &mut entities, "(entities: {1: (Health: 1)})");
        assert_eq!(counts.map(|counts| counts.spawned), Ok(1));
        assert_ne!(entities[&1], first);
        assert_eq!(world.get::<Health>(entities[&1]), Some(&Health(1)));
    }
}
