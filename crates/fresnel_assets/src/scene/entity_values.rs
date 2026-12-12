//! Entities as values, out of any world: what the editor copies, pastes and places, and what prefab files hold
//! (ADR 0069): files of the scenes' form, whose entities are made again wherever a prefab is placed.

use fresnel_ecs::{Entity, World};

use super::component::SaveProblem;
use super::registry::SceneRegistry;
use super::save::entities_text;
use super::sync::read_components;
use super::value::SceneValue;
use super::{Scene, SceneProblem, parse};
use crate::Error;

/// An entity of a scene or prefab file, as values: its number in the file, and each of its components by name, as
/// its saved form's value, every field included.
#[derive(Clone, Debug, PartialEq)]
pub struct EntityValues {
    /// Its number in the file.
    pub number: u32,
    /// Its components, by name.
    pub components: Vec<(&'static str, SceneValue)>,
}

impl SceneRegistry {
    /// The entities of `text`, a scene or prefab file, by number, their components read as values: as a scene of
    /// that file would spawn them, every component read through the registry.
    ///
    /// # Errors
    ///
    /// Every [`SceneProblem`] of the file: not a scene's form, a component no one registered, a value not of its
    /// component's form, each with its line.
    pub fn read_entities(&self, text: &[u8]) -> Result<Vec<EntityValues>, Vec<SceneProblem>> {
        let scene: Scene = parse::parse(text).map_err(|problem| vec![problem])?;
        let read = read_components(self, &scene, |registration, ron| {
            (registration.read_value)(ron)
        })?;
        Ok(read
            .into_iter()
            .map(|entity| EntityValues {
                number: entity.id,
                components: entity
                    .components
                    .into_iter()
                    .map(|(registration, value)| (registration.name, value))
                    .collect(),
            })
            .collect())
    }

    /// The text of a file holding `entities`, in the form scene files are saved in ([`save_scene`]): a prefab's.
    ///
    /// [`save_scene`]: super::save_scene
    ///
    /// # Errors
    ///
    /// [`Error::SaveScene`] if a component is not registered, or its value cannot be written.
    pub fn write_entities(&self, entities: &[EntityValues]) -> Result<String, Error> {
        entities_text(self, entities)
    }

    /// The registered components `entity` of `world` holds, by name, each as its saved form's value, every field
    /// included: what copying it takes. None if it is not alive.
    ///
    /// # Errors
    ///
    /// The name of the first component that cannot be written, and why: one holding an asset made in code.
    pub fn values_of(
        &self,
        world: &World,
        entity: Entity,
    ) -> Result<Vec<(&'static str, SceneValue)>, (&'static str, SaveProblem)> {
        self.iter()
            .filter_map(|registration| {
                let value = (registration.value)(world, entity)?;
                Some(
                    value
                        .map(|value| (registration.name, value))
                        .map_err(|problem| (registration.name, problem)),
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::test_support::Health;
    use crate::scene::value::Number;

    fn registry() -> SceneRegistry {
        let mut registry = SceneRegistry::new();
        registry.register::<Health>();
        registry
    }

    #[test]
    fn a_prefab_reads_as_values_and_writes_back_as_it_was() {
        let text = "(\n    entities: {\n        1: (\n            Health: 3,\n        ),\n        2: (),\n    },\n)\n";
        let registry = registry();
        let entities = registry.read_entities(text.as_bytes()).unwrap();
        assert_eq!(
            entities,
            [
                EntityValues {
                    number: 1,
                    components: vec![("Health", SceneValue::Number(Number::U32(3)))],
                },
                EntityValues {
                    number: 2,
                    components: Vec::new(),
                },
            ]
        );
        assert_eq!(registry.write_entities(&entities).unwrap(), text);
        assert_eq!(
            registry.write_entities(&[]).unwrap(),
            "(\n    entities: {},\n)\n"
        );
    }

    #[test]
    fn a_prefab_that_cannot_be_read_says_where() {
        let problems = registry()
            .read_entities(b"(entities: {1: (Health: \"full\"), 2: (Healt: 1)})")
            .unwrap_err();
        assert_eq!(problems.len(), 2);
        assert!(matches!(
            problems[0],
            SceneProblem::InvalidComponent { entity: 1, .. }
        ));
        assert!(matches!(
            problems[1],
            SceneProblem::UnknownComponent { entity: 2, .. }
        ));
        let syntax = registry().read_entities(b"(entities: [])").unwrap_err();
        assert!(matches!(syntax[..], [SceneProblem::Syntax { .. }]));
    }

    #[test]
    fn an_entity_copies_as_its_components_values() {
        let registry = registry();
        let mut world = World::new();
        let healthy = world.spawn((Health(5),));
        assert_eq!(
            registry.values_of(&world, healthy),
            Ok(vec![("Health", SceneValue::Number(Number::U32(5)))])
        );
        let unregistered = world.spawn(());
        assert_eq!(registry.values_of(&world, unregistered), Ok(Vec::new()));
    }
}
