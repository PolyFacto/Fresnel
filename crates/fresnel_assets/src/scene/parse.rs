//! Reading a scene file: its entities, and each of their components kept as RON text, with where it lies in the
//! file, until the component type its name designates reads it.

use std::fmt;
use std::marker::PhantomData;

use ron::value::RawValue;
use serde::Deserialize;
use serde::de::{self, Deserializer, MapAccess, Visitor};

use super::{ComponentSource, FIRST_NUMBER, Scene, SceneEntity, SceneProblem};
use crate::ron_syntax::{self, TextPosition};

/// The file as written. Named like scenes, so that a file may start with `Scene(`.
#[derive(Deserialize)]
#[serde(rename = "Scene", deny_unknown_fields)]
struct SceneFile<'a> {
    #[serde(borrow)]
    entities: Entities<'a>,
    /// The lowest number no entity of the file ever had, when its last entities were removed: `0` otherwise.
    #[serde(default)]
    next_entity: u32,
}

/// The entities of a file, by number (`1: (...)`), in the file's order.
struct Entities<'a>(Vec<(u32, Components<'a>)>);

/// The components of an entity, by name (`Position: (...)`), in the file's order, each value as written.
struct Components<'a>(Vec<(String, &'a RawValue)>);

/// Reads the scene file `bytes`: its entities, by number, each holding its components as written.
pub(super) fn parse(bytes: &[u8]) -> Result<Scene, SceneProblem> {
    let text = std::str::from_utf8(bytes).map_err(|error| SceneProblem::Syntax {
        line: 1,
        column: 1,
        message: format!("the file is not UTF-8 text: {error}"),
    })?;
    let file: SceneFile = ron::from_str(text).map_err(|error| {
        let (line, column, message) = ron_syntax::locate(&error);
        SceneProblem::Syntax {
            line,
            column,
            message,
        }
    })?;
    let mut entities: Vec<SceneEntity> = file
        .entities
        .0
        .into_iter()
        .map(|(id, components)| SceneEntity {
            id,
            components: components
                .0
                .into_iter()
                .map(|(name, value)| ComponentSource {
                    name,
                    ron: value.get_ron().to_owned(),
                    at: TextPosition::of(value.get_ron(), text),
                })
                .collect(),
        })
        .collect();
    entities.sort_unstable_by_key(|entity| entity.id);
    let first_unused = entities
        .last()
        .map_or(FIRST_NUMBER, |entity| entity.id.saturating_add(1))
        .max(file.next_entity)
        .max(FIRST_NUMBER);
    Ok(Scene {
        entities: entities.into(),
        first_unused,
    })
}

impl<'de: 'a, 'a> Deserialize<'de> for Entities<'a> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(EntitiesVisitor(PhantomData))
    }
}

struct EntitiesVisitor<'a>(PhantomData<&'a ()>);

impl<'de: 'a, 'a> Visitor<'de> for EntitiesVisitor<'a> {
    type Value = Entities<'a>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a map of entities by number")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut entities: Vec<(u32, Components<'a>)> = Vec::new();
        while let Some(id) = map.next_key::<u32>()? {
            if entities.iter().any(|&(seen, _)| seen == id) {
                return Err(de::Error::custom(format!("entity {id} appears twice")));
            }
            entities.push((id, map.next_value()?));
        }
        Ok(Entities(entities))
    }
}

impl<'de: 'a, 'a> Deserialize<'de> for Components<'a> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // A struct whose fields are the components' names: `(Position: (..), Sprite: (..))`.
        deserializer.deserialize_struct("Components", &[], ComponentsVisitor(PhantomData))
    }
}

struct ComponentsVisitor<'a>(PhantomData<&'a ()>);

impl<'de: 'a, 'a> Visitor<'de> for ComponentsVisitor<'a> {
    type Value = Components<'a>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the components of an entity, by name")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut components: Vec<(String, &'a RawValue)> = Vec::new();
        while let Some(name) = map.next_key::<String>()? {
            if components.iter().any(|(seen, _)| *seen == name) {
                return Err(de::Error::custom(format!(
                    "the entity holds `{name}` twice"
                )));
            }
            components.push((name, map.next_value()?));
        }
        Ok(Components(components))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_text(text: &str) -> Result<Scene, SceneProblem> {
        parse(text.as_bytes())
    }

    fn syntax_error(text: &str) -> (usize, usize, String) {
        match parse_text(text) {
            Err(SceneProblem::Syntax {
                line,
                column,
                message,
            }) => (line, column, message),
            other => panic!("expected a syntax error, got {other:?}"),
        }
    }

    #[test]
    fn entities_are_read_by_number_with_their_components_as_written() {
        let text = "(\n    entities: {\n        7: (),\n        2: (\n            Position: (2.0, 3.0, 0.0),\n            Sprite: (\n                texture: \"a.png\",\n            ),\n        ),\n    },\n)\n";
        let scene = parse_text(text).unwrap();
        let ids: Vec<u32> = scene.entities.iter().map(|entity| entity.id).collect();
        assert_eq!(ids, [2, 7], "in increasing order");
        let components = &scene.entities[0].components;
        assert_eq!(components[0].name, "Position");
        assert_eq!(components[0].ron, "(2.0, 3.0, 0.0)");
        assert_eq!(
            components[0].at,
            TextPosition {
                line: 5,
                column: 23
            }
        );
        assert_eq!(components[1].name, "Sprite");
        assert_eq!(
            components[1].ron,
            "(\n                texture: \"a.png\",\n            )"
        );
        assert_eq!(
            components[1].at,
            TextPosition {
                line: 6,
                column: 21
            }
        );
        assert!(scene.entities[1].components.is_empty());
    }

    #[test]
    fn numbers_are_never_reused() {
        assert_eq!(parse_text("(entities: {})").unwrap().first_unused, 1);
        assert_eq!(
            parse_text("(entities: {3: (), 8: ()})")
                .unwrap()
                .first_unused,
            9
        );
        let removed_last = "(entities: {3: ()}, next_entity: 12)";
        assert_eq!(parse_text(removed_last).unwrap().first_unused, 12);
    }

    #[test]
    fn a_file_may_name_its_type_and_hold_comments() {
        let scene = parse_text("// The arena.\nScene(entities: {1: (Tag: ())})").unwrap();
        assert_eq!(scene.entities.len(), 1);
        assert!(parse_text("(entities: {})").unwrap().entities.is_empty());
    }

    #[test]
    fn an_entity_named_twice_is_refused_where_it_appears_again() {
        let (line, _, message) = syntax_error("(entities: {\n1: (),\n1: (),\n})");
        assert_eq!(line, 3);
        assert_eq!(message, "entity 1 appears twice");
    }

    #[test]
    fn a_component_held_twice_is_refused() {
        let (line, _, message) = syntax_error("(entities: {1: (\nTag: (),\nTag: (),\n)})");
        assert_eq!(line, 3);
        assert_eq!(message, "the entity holds `Tag` twice");
    }

    #[test]
    fn text_that_is_no_scene_is_refused_with_its_place() {
        let (line, column, _) = syntax_error("(\n  entitites: {},\n)");
        assert_eq!((line, column), (2, 3), "a field scenes do not have");
        let (line, _, _) = syntax_error("(entities: {\n1: 5,\n})");
        assert_eq!(line, 2, "an entity that is not a list of components");
        let (_, _, message) = syntax_error("(entities: {\nhero: (),\n})");
        assert_eq!(
            message, "Expected integer",
            "an entity that is not numbered"
        );
        syntax_error("(entities: {1: (Position: (1.0, 2.0)}");
        assert!(matches!(parse(&[0xFF]), Err(SceneProblem::Syntax { .. })));
    }
}
