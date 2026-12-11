//! The engine's global tables scripts call: `world`, `scene`, `events`, `input`, `time`, `script`.

use fresnel_assets::{Assets, Scene, SceneSpawner};
use fresnel_ecs::{Entity, QueryState, World};
use mlua::{Function, Lua, Table, Value, Variadic, Vector};

use super::components::AssignedValue;
use super::context::{script_error, with_world};
use super::convert::fields;
use crate::event::{ScriptEvent, ScriptEvents};
use crate::side::Side;
use crate::tags::Tags;
use crate::value::{ScriptValue, entity_number};

/// Sets the engine's global tables of side `S` in `globals`, each read-only.
///
/// # Errors
///
/// An error of the virtual machine if it lacks memory.
pub(crate) fn set_globals<S: Side>(lua: &Lua, globals: &Table) -> mlua::Result<()> {
    let tables = [
        ("world", world_table(lua)?),
        ("scene", scene_table(lua)?),
        ("events", events_table::<S>(lua)?),
        ("input", input_table::<S>(lua)?),
        ("time", time_table::<S>(lua)?),
        ("script", script_table::<S>(lua)?),
    ];
    for (name, table) in tables {
        table.set_readonly(true);
        globals.raw_set(name, table)?;
    }
    Ok(())
}

/// `world`: spawning and despawning entities, finding them.
fn world_table(lua: &Lua) -> mlua::Result<Table> {
    table(
        lua,
        [
            ("spawn", lua.create_function(spawn)?),
            (
                "despawn",
                lua.create_function(|lua, entity: f64| {
                    with_world(lua, |world, _| {
                        if let Some(entity) = ScriptValue::Number(entity).entity(world) {
                            world.despawn(entity).map_err(|error| error.to_string())?;
                        }
                        Ok(())
                    })
                })?,
            ),
            (
                "exists",
                lua.create_function(|lua, entity: f64| {
                    with_world(lua, |world, _| {
                        Ok(ScriptValue::Number(entity).entity(world).is_some())
                    })
                })?,
            ),
            ("query", lua.create_function(query)?),
            (
                "tagged",
                lua.create_function(|lua, tag: String| {
                    let entities = with_world(lua, |world, _| Ok(tagged(world, &tag)))?;
                    entity_list(lua, &entities)
                })?,
            ),
        ],
    )
}

/// `world.spawn(components?)`: a new entity, with the components of the table, by name.
fn spawn(lua: &Lua, components: Option<Table>) -> mlua::Result<f64> {
    let mut assigned = Vec::new();
    if let Some(components) = components {
        for pair in components.pairs::<String, Value>() {
            let (name, value) = pair?;
            let value = AssignedValue::of(&value)
                .map_err(|problem| script_error(lua, &format!("`{name}`: {problem}")))?;
            assigned.push((name, value));
        }
    }
    // In the order of their names, the same on every machine.
    assigned.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
    with_world(lua, |world, api| {
        let entity = world.spawn(());
        for (name, value) in &assigned {
            let component = api
                .component(name)
                .ok_or_else(|| format!("no component is named `{name}`"))?;
            component
                .assign(world, entity, value.as_assigned())
                .map_err(|problem| format!("`{name}`: {problem}"))?;
        }
        Ok(entity_number(entity))
    })
}

/// `world.query(...)`: every entity with all the components named, sorted.
fn query(lua: &Lua, names: Variadic<String>) -> mlua::Result<Table> {
    let entities = with_world(lua, |world, api| {
        let components = names
            .iter()
            .map(|name| {
                api.component(name)
                    .ok_or_else(|| format!("no component is named `{name}`"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let Some((first, others)) = components.split_first() else {
            return Err("`world.query` needs the components to look for".to_owned());
        };
        let mut entities = (first.entities)(world);
        entities.retain(|&entity| {
            others
                .iter()
                .all(|component| (component.has)(world, entity))
        });
        Ok(entities)
    })?;
    entity_list(lua, &entities)
}

/// Every entity with the tag `tag`, sorted.
fn tagged(world: &mut World, tag: &str) -> Vec<Entity> {
    let mut entities: Vec<Entity> = QueryState::<(Entity, &Tags)>::new(world)
        .iter(world)
        .filter(|(_, tags)| tags.0.iter().any(|held| held == tag))
        .map(|(entity, _)| entity)
        .collect();
    entities.sort_unstable();
    entities
}

/// `scene`: entities of the scenes, by their number in the scene's file.
fn scene_table(lua: &Lua) -> mlua::Result<Table> {
    table(
        lua,
        [(
            "entity",
            lua.create_function(|lua, (path, number): (String, u32)| {
                let entity = with_world(lua, |world, _| {
                    let (Some(scenes), Some(spawner)) = (
                        world.resource::<Assets<Scene>>(),
                        world.resource::<SceneSpawner>(),
                    ) else {
                        return Ok(None);
                    };
                    Ok(scenes
                        .handles()
                        .find(|&handle| {
                            scenes
                                .path(handle)
                                .is_some_and(|scene| scene.as_str() == path)
                        })
                        .and_then(|handle| spawner.entity(handle, number)))
                })?;
                Ok(entity.map(entity_number))
            })?,
        )],
    )
}

/// `events`: sending events to the scripts.
fn events_table<S: Side>(lua: &Lua) -> mlua::Result<Table> {
    table(
        lua,
        [(
            "send",
            lua.create_function(
                |lua, (name, values, target): (String, Option<Table>, Option<f64>)| {
                    if !is_identifier(&name) {
                        return Err(script_error(
                            lua,
                            &format!("`{name}` is not a name an event can have"),
                        ));
                    }
                    let values = values
                        .map(|values| fields(&values))
                        .transpose()
                        .map_err(|problem| script_error(lua, &problem))?;
                    with_world(lua, |world, _| {
                        let mut event = ScriptEvent::new(name);
                        if let Some(target) = target {
                            let entity = ScriptValue::Number(target)
                                .entity(world)
                                .ok_or("the event's target no longer exists")?;
                            event = event.target(entity);
                        }
                        for (field, value) in values.into_iter().flatten() {
                            event = event.with(field, value);
                        }
                        world
                            .resource_mut::<ScriptEvents<S>>()
                            .expect("scripting adds its events")
                            .send(event);
                        Ok(())
                    })
                },
            )?,
        )],
    )
}

/// `input`: the player's actions, by name.
fn input_table<S: Side>(lua: &Lua) -> mlua::Result<Table> {
    /// Reads the button action `name` through `read`.
    fn button<S: Side>(
        lua: &Lua,
        read: fn(&fresnel_app::ButtonSnapshot) -> bool,
    ) -> mlua::Result<Function> {
        lua.create_function(move |lua, name: String| {
            with_world(lua, |world, _| match S::actions(world) {
                Some(actions) => actions
                    .button(&name)
                    .map(read)
                    .ok_or_else(|| format!("no button action is named `{name}`")),
                None => Ok(false),
            })
        })
    }
    table(
        lua,
        [
            ("is_pressed", button::<S>(lua, |button| button.is_pressed)?),
            (
                "just_pressed",
                button::<S>(lua, |button| button.just_pressed)?,
            ),
            (
                "just_released",
                button::<S>(lua, |button| button.just_released)?,
            ),
            (
                "axis",
                lua.create_function(|lua, name: String| {
                    let direction = with_world(lua, |world, _| match S::actions(world) {
                        Some(actions) => actions
                            .axis(&name)
                            .ok_or_else(|| format!("no axis action is named `{name}`")),
                        None => Ok(fresnel_core::math::Vec2::ZERO),
                    })?;
                    Ok(Vector::new(direction.x, direction.y, 0.0))
                })?,
            ),
        ],
    )
}

/// `time`: the side's clock.
fn time_table<S: Side>(lua: &Lua) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    for &(name, _, read) in S::clock() {
        let function = lua.create_function(move |lua, ()| {
            with_world(lua, |world, _| {
                read(world).ok_or_else(|| format!("`time.{name}` is not running"))
            })
        })?;
        table.raw_set(name, function)?;
    }
    Ok(table)
}

/// `script`: what scripts know of where they run.
fn script_table<S: Side>(lua: &Lua) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.raw_set("side", S::NAME)?;
    Ok(table)
}

/// A table of the functions `functions`, by name.
fn table<const N: usize>(lua: &Lua, functions: [(&str, Function); N]) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    for (name, function) in functions {
        table.raw_set(name, function)?;
    }
    Ok(table)
}

/// A Luau list of `entities`.
fn entity_list(lua: &Lua, entities: &[Entity]) -> mlua::Result<Table> {
    lua.create_sequence_from(entities.iter().map(|&entity| entity_number(entity)))
}

/// Whether `name` is a Luau identifier, so that `on_<name>` names a handler.
fn is_identifier(name: &str) -> bool {
    let mut characters = name.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
}
