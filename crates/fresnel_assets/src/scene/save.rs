//! Writing a scene's entities back to its file, always the same way: entities by number, components by name,
//! fields in their declared order, four spaces of indentation. A file loaded and saved again is therefore
//! unchanged, and the diff of a saved file shows only what changed.

use std::fmt::Write;

use fresnel_ecs::{Entity, World};
use ron::ser::PrettyConfig;
use serde::Serialize;

use super::component::SaveProblem;
use super::defaults::without_defaults;
use super::registry::SceneRegistry;
use super::{Scene, SceneSpawner};
use crate::{Error, Handle};

/// One level of indentation of scene files.
const INDENT: &str = "    ";
/// Indentation levels of the entities in a scene file: inside the scene, inside its map of entities.
const ENTITY_DEPTH: usize = 2;
/// Indentation levels of the components in a scene file: inside their entity.
const COMPONENT_DEPTH: usize = 3;

/// The scene file of the entities `scene` spawned (see [`SceneSpawner`]), as they are now in `world`: the text
/// to write to the scene's file on disk.
///
/// Each entity keeps its number; entities despawned since are left out. Each holds its components that the
/// [`SceneRegistry`] resource knows, written as their [`Saved`](super::SceneComponent::Saved) form, fields at
/// their default value left out: a field the form reads back to the same value when it is left out. Comments of the file the scene was loaded from are not kept.
///
/// # Errors
///
/// [`Error::SceneNotSpawned`] if the world's [`SceneSpawner`] has not spawned `scene`; [`Error::SaveScene`] if a
/// component cannot be written, such as one holding an asset made in code, which no file names.
pub fn save_scene(world: &World, scene: Handle<Scene>) -> Result<String, Error> {
    let entities = world
        .resource::<SceneSpawner>()
        .and_then(|spawner| spawner.entities(scene))
        .ok_or(Error::SceneNotSpawned { scene })?;
    let no_component = SceneRegistry::new();
    let registry = world.resource::<SceneRegistry>().unwrap_or(&no_component);
    let mut text = String::new();
    let mut alive = entities
        .iter()
        .filter(|&(_, &entity)| world.is_alive(entity))
        .peekable();
    if alive.peek().is_none() {
        text.push_str("(\n    entities: {},\n)\n");
        return Ok(text);
    }
    text.push_str("(\n    entities: {\n");
    for (&id, &entity) in alive {
        write_entity(&mut text, world, registry, id, entity)?;
    }
    text.push_str("    },\n)\n");
    Ok(text)
}

/// Writes the entity numbered `id` to `text`, with its registered components.
fn write_entity(
    text: &mut String,
    world: &World,
    registry: &SceneRegistry,
    id: u32,
    entity: Entity,
) -> Result<(), Error> {
    let entity_indent = INDENT.repeat(ENTITY_DEPTH);
    let component_indent = INDENT.repeat(COMPONENT_DEPTH);
    let mut components = registry.iter().filter_map(|registration| {
        let value = (registration.value)(world, entity)?;
        Some(
            value
                .and_then(|value| component_ron(&without_defaults(&value, registration.normalize)))
                .map(|ron| (registration.name, ron))
                .map_err(|problem| Error::SaveScene {
                    entity: id,
                    component: registration.name,
                    problem,
                }),
        )
    });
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
    ron::ser::to_string_pretty(saved, config).map_err(|error| SaveProblem::Serialize {
        message: error.to_string(),
    })
}
