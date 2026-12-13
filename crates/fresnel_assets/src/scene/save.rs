//! Writing a scene's entities back to its file, always the same way: entities by number, components by name,
//! fields in their declared order, four spaces of indentation. A file loaded and saved again is therefore
//! unchanged, and the diff of a saved file shows only what changed. Prefab files are written the same way.

use std::fmt::Write;

use fresnel_ecs::World;
use ron::ser::PrettyConfig;
use serde::Serialize;

use super::component::SaveProblem;
use super::component_ron_options;
use super::defaults::without_defaults;
use super::registry::{Registration, SceneRegistry};
use super::value::SceneValue;
use super::{EntityValues, FIRST_NUMBER, Scene, SceneSpawner};
use crate::{Error, Handle};

/// One level of indentation of scene files.
const INDENT: &str = "    ";
/// Indentation levels of the entities in a scene file: inside the scene, inside its map of entities.
const ENTITY_DEPTH: usize = 2;
/// Indentation levels of the components in a scene file: inside their entity.
const COMPONENT_DEPTH: usize = 3;

/// A component written: its name, and its value as RON text, its lines not indented yet.
type WrittenComponent = Result<(&'static str, String), Error>;

/// The scene file of the entities `scene` spawned (see [`SceneSpawner`]), as they are now in `world`: the text
/// to write to the scene's file on disk.
///
/// Each entity keeps its number; entities despawned since are left out. Each holds its components that the
/// [`SceneRegistry`] resource knows, written as their [`Saved`](super::SceneComponent::Saved) form, fields at
/// their default value left out: a field the form reads back to the same value when it is left out. Comments of
/// the file the scene was loaded from are not kept. When the entities numbered last are gone, the file says which
/// number comes next (`next_entity`), so that theirs are never given to another entity.
///
/// # Errors
///
/// [`Error::SceneNotSpawned`] if the world's [`SceneSpawner`] has not spawned `scene`; [`Error::SaveScene`] if a
/// component cannot be written, such as one holding an asset made in code, which no file names.
pub fn save_scene(world: &World, scene: Handle<Scene>) -> Result<String, Error> {
    let spawner = world
        .resource::<SceneSpawner>()
        .ok_or(Error::SceneNotSpawned { scene })?;
    let (Some(entities), Some(first_unused)) =
        (spawner.entities(scene), spawner.first_unused(scene))
    else {
        return Err(Error::SceneNotSpawned { scene });
    };
    let no_component = SceneRegistry::new();
    let registry = world.resource::<SceneRegistry>().unwrap_or(&no_component);
    let alive = entities
        .iter()
        .filter(|&(_, &entity)| world.is_alive(entity));
    let next = alive
        .clone()
        .next_back()
        .map_or(FIRST_NUMBER, |(&id, _)| id + 1);
    let mut text = String::new();
    write_entities(
        &mut text,
        alive.map(|(&id, &entity)| {
            let components = registry.iter().filter_map(move |registration| {
                let value = (registration.value)(world, entity)?;
                Some(written(id, registration, value.as_ref()))
            });
            (id, components)
        }),
    )?;
    if first_unused > next {
        writeln!(text, "{INDENT}next_entity: {first_unused},")
            .expect("writing to a string cannot fail");
    }
    text.push_str(")\n");
    Ok(text)
}

/// The text of a file holding `entities`, each with its number and its components as values, in the form
/// [`save_scene`] writes: a prefab's file (ADR 0069).
///
/// # Errors
///
/// [`Error::SaveScene`] if a component is not registered in `registry`, or its value cannot be written.
pub(super) fn entities_text(
    registry: &SceneRegistry,
    entities: &[EntityValues],
) -> Result<String, Error> {
    let mut text = String::new();
    write_entities(
        &mut text,
        entities.iter().map(|entity| {
            let mut components: Vec<_> = entity.components.iter().collect();
            // In the order the registry lists them, as scene files write them.
            components.sort_by_key(|(name, _)| *name);
            let components = components
                .into_iter()
                .map(|(name, value)| match registry.get(name) {
                    Some(registration) => written(entity.number, registration, Ok(value)),
                    None => Err(Error::SaveScene {
                        entity: entity.number,
                        component: name,
                        problem: SaveProblem::Serialize {
                            message: "no scene component is registered under this name".to_owned(),
                        },
                    }),
                });
            (entity.number, components)
        }),
    )?;
    text.push_str(")\n");
    Ok(text)
}

/// The component of `registration`, of the entity numbered `id`, of `value`, written: fields at their default
/// value left out.
fn written(
    id: u32,
    registration: &Registration,
    value: Result<&SceneValue, &SaveProblem>,
) -> WrittenComponent {
    value
        .map_err(Clone::clone)
        .and_then(|value| component_ron(&without_defaults(value, registration.normalize)))
        .map(|ron| (registration.name, ron))
        .map_err(|problem| Error::SaveScene {
            entity: id,
            component: registration.name,
            problem,
        })
}

/// Writes the opening of a scene file and its map of `entities` to `text`, each entity with its number and its
/// components, by name.
fn write_entities<C: Iterator<Item = WrittenComponent>>(
    text: &mut String,
    entities: impl Iterator<Item = (u32, C)>,
) -> Result<(), Error> {
    let mut entities = entities.peekable();
    if entities.peek().is_none() {
        text.push_str("(\n    entities: {},\n");
        return Ok(());
    }
    text.push_str("(\n    entities: {\n");
    for (id, components) in entities {
        write_entity(text, id, components)?;
    }
    text.push_str("    },\n");
    Ok(())
}

/// Writes the entity numbered `id` to `text`, with its `components`.
fn write_entity(
    text: &mut String,
    id: u32,
    mut components: impl Iterator<Item = WrittenComponent>,
) -> Result<(), Error> {
    let entity_indent = INDENT.repeat(ENTITY_DEPTH);
    let component_indent = INDENT.repeat(COMPONENT_DEPTH);
    let Some(first) = components.next() else {
        writeln!(text, "{entity_indent}{id}: (),").expect("writing to a string cannot fail");
        return Ok(());
    };
    writeln!(text, "{entity_indent}{id}: (").expect("writing to a string cannot fail");
    for component in std::iter::once(first).chain(components) {
        let (name, ron) = component?;
        // The value's own lines, after its first, are indented as deep as the component.
        let ron = ron.replace('\n', &format!("\n{component_indent}"));
        writeln!(text, "{component_indent}{name}: {ron},")
            .expect("writing to a string cannot fail");
    }
    writeln!(text, "{entity_indent}),").expect("writing to a string cannot fail");
    Ok(())
}

/// `saved`, a component's form in scene files, as RON text written the scene files' way, its lines not indented
/// yet.
pub(crate) fn component_ron(saved: &impl Serialize) -> Result<String, SaveProblem> {
    let config = PrettyConfig::new()
        .indentor(INDENT.to_owned())
        .new_line("\n".to_owned());
    component_ron_options()
        .to_string_pretty(saved, config)
        .map_err(|error| SaveProblem::Serialize {
            message: error.to_string(),
        })
}
