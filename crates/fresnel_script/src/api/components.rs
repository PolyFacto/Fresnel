//! Components as scripts reach them: a global per component, indexed by entity.
//!
//! - `Position[ball]` reads a value component, `Position[ball] = p` writes it (adding it if missing),
//!   `Position[ball] = nil` removes it;
//! - `PointLight[torch]` is a view of a component with fields, `PointLight[torch].intensity_lm = 800` writes one
//!   in place, `PointLight[torch] = { intensity_lm = 800 }` sets the whole component;
//! - `Ball.shoot(ball, velocity_change)` calls a method; `get_many` and `set_many` read and write many entities in
//!   one call.

use fresnel_ecs::{Entity, World};
use mlua::{Function, Lua, MetaMethod, Table, UserData, UserDataMethods, Value};

use super::context::{script_error, with_world};
use super::convert::{fields, from_lua, to_lua};
use super::libraries::library_table;
use crate::component::{Assigned, ComponentAccess};
use crate::registry::ApiContents;
use crate::value::ScriptValue;

/// Name of the function reading a value, or a field, of many entities.
const GET_MANY: &str = "get_many";
/// Name of the function writing a value, or a field, of many entities.
const SET_MANY: &str = "set_many";

/// The globals of what the game registered, kept in a virtual machine's app data: its components' and its
/// libraries', where they are set, and the functions of each component.
pub(crate) struct RegisteredGlobals {
    /// The table scripts' globals read before Luau's, where these globals are set.
    pub(crate) table: Table,
    /// The functions of each component installed, by the component's index in the API.
    functions: Vec<Table>,
    /// How many of the API's libraries were seen, those of the other side included.
    libraries_seen: usize,
}

impl RegisteredGlobals {
    pub(crate) fn new(table: Table) -> Self {
        Self {
            table,
            functions: Vec::new(),
            libraries_seen: 0,
        }
    }

    /// Sets the globals of the components, and of the libraries of side `side`, registered since the previous
    /// call.
    ///
    /// # Errors
    ///
    /// An error of the virtual machine if it lacks memory.
    pub(crate) fn install(&mut self, lua: &Lua, api: &ApiContents, side: &str) -> mlua::Result<()> {
        for (index, component) in api.components.iter().enumerate().skip(self.functions.len()) {
            self.functions.push(functions(lua, index, component)?);
            self.table
                .raw_set(component.name, ComponentGlobal { index })?;
        }
        for registered in api.libraries.iter().skip(self.libraries_seen) {
            if registered.side == side {
                self.table.raw_set(
                    registered.library.name,
                    library_table(lua, registered.library)?,
                )?;
            }
        }
        self.libraries_seen = api.libraries.len();
        Ok(())
    }
}

/// A component's global, `PointLight`: indexed by entity.
struct ComponentGlobal {
    /// The component's index in the API.
    index: usize,
}

impl UserData for ComponentGlobal {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |lua, global, key: Value| {
            if let Value::String(name) = &key {
                let functions = lua
                    .app_data_ref::<RegisteredGlobals>()
                    .and_then(|globals| globals.functions.get(global.index).cloned());
                return match functions {
                    Some(functions) => functions.raw_get::<Value>(name.clone()),
                    None => Ok(Value::Nil),
                };
            }
            let index = global.index;
            let read = with_world(lua, |world, api| {
                let component = &api.components[index];
                let Some(entity) = entity_key(&key, world)? else {
                    return Ok(Read::Nothing);
                };
                Ok(match &component.value {
                    Some(value) => (value.get)(world, entity).map_or(Read::Nothing, Read::Value),
                    None if (component.has)(world, entity) => {
                        Read::View(ComponentView { index, entity })
                    }
                    None => Read::Nothing,
                })
            })?;
            match read {
                Read::Nothing => Ok(Value::Nil),
                Read::Value(value) => to_lua(lua, &value),
                Read::View(view) => lua.create_userdata(view).map(Value::UserData),
            }
        });
        methods.add_meta_method(
            MetaMethod::NewIndex,
            |lua, global, (key, value): (Value, Value)| {
                let assigned =
                    AssignedValue::of(&value).map_err(|problem| script_error(lua, &problem))?;
                let index = global.index;
                with_world(lua, |world, api| {
                    let component = &api.components[index];
                    let entity = entity_key(&key, world)?.ok_or_else(|| {
                        format!(
                            "`{}` is indexed by entity, not by {}",
                            component.name,
                            key.type_name()
                        )
                    })?;
                    component
                        .assign(world, entity, assigned.as_assigned())
                        .map_err(|problem| format!("`{}`: {problem}", component.name))
                })
            },
        );
    }
}

/// A view of one entity's component with fields: `PointLight[torch]`, whose fields read and write it in place.
struct ComponentView {
    index: usize,
    entity: Entity,
}

impl UserData for ComponentView {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |lua, view, name: String| {
            let (index, entity) = (view.index, view.entity);
            let value = with_world(lua, |world, api| {
                let component = &api.components[index];
                let field = component
                    .field(&name)
                    .ok_or_else(|| component.no_field(&name))?;
                (field.get)(world, entity)
                    .ok_or_else(|| format!("the entity no longer has `{}`", component.name))
            })?;
            to_lua(lua, &value)
        });
        methods.add_meta_method(
            MetaMethod::NewIndex,
            |lua, view, (name, value): (String, Value)| {
                let value = from_lua(&value).map_err(|problem| script_error(lua, &problem))?;
                let (index, entity) = (view.index, view.entity);
                with_world(lua, |world, api| {
                    let component = &api.components[index];
                    let field = component
                        .field(&name)
                        .ok_or_else(|| component.no_field(&name))?;
                    let set = field
                        .set
                        .as_ref()
                        .ok_or_else(|| component.read_only_field(&name))?;
                    set(world, entity, &value)
                        .map_err(|problem| format!("`{}.{name}` {problem}", component.name))
                })
            },
        );
    }
}

/// What reading a component's global gives.
enum Read {
    Nothing,
    Value(ScriptValue),
    View(ComponentView),
}

/// What a script assigned to a component, converted before the world is reached.
pub(super) enum AssignedValue {
    Nothing,
    Value(ScriptValue),
    Fields(Vec<(String, ScriptValue)>),
}

impl AssignedValue {
    /// What `value` assigns: `nil` removes the component, a table without list items gives its fields, anything
    /// else is a value.
    pub(super) fn of(value: &Value) -> Result<Self, String> {
        Ok(match value {
            Value::Nil => Self::Nothing,
            Value::Table(table) if table.raw_len() == 0 => Self::Fields(fields(table)?),
            other => Self::Value(from_lua(other)?),
        })
    }

    pub(super) fn as_assigned(&self) -> Assigned<'_> {
        match self {
            Self::Nothing => Assigned::Nothing,
            Self::Value(value) => Assigned::Value(value),
            Self::Fields(fields) => Assigned::Fields(fields),
        }
    }
}

/// The entity a script indexes a component's global with: `None` for a number naming no live entity.
fn entity_key(key: &Value, world: &World) -> Result<Option<Entity>, String> {
    match number(key) {
        Some(number) => Ok(ScriptValue::Number(number).entity(world)),
        None => Err(format!(
            "a component is indexed by entity, not by {}",
            key.type_name()
        )),
    }
}

/// The number `value` holds: `mlua` gives whole numbers as integers.
fn number(value: &Value) -> Option<f64> {
    match *value {
        Value::Number(number) => Some(number),
        // Luau's numbers are `f64`: an integer from one is exact.
        Value::Integer(integer) => Some(integer as f64),
        _ => None,
    }
}

/// The functions of the component at `index` of the API: its methods, `get_many` and `set_many`.
fn functions(lua: &Lua, index: usize, component: &ComponentAccess) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    for method in &component.methods {
        let name = method.name;
        table.raw_set(name, method_function(lua, index, name)?)?;
    }
    table.raw_set(GET_MANY, get_many(lua, index)?)?;
    table.raw_set(SET_MANY, set_many(lua, index)?)?;
    table.set_readonly(true);
    Ok(table)
}

/// `Component.method(entity, argument)`.
fn method_function(lua: &Lua, index: usize, name: &'static str) -> mlua::Result<Function> {
    lua.create_function(move |lua, (entity, argument): (Value, Value)| {
        let argument = from_lua(&argument).map_err(|problem| script_error(lua, &problem))?;
        with_world(lua, |world, api| {
            let component = &api.components[index];
            let method = component
                .method(name)
                .expect("functions are made from the component's methods");
            let entity = entity_key(&entity, world)?.ok_or("the entity no longer exists")?;
            (method.call)(world, entity, &argument)
                .map_err(|problem| format!("`{}.{name}` {problem}", component.name))
        })
    })
}

/// `Component.get_many(entities, field?)`: the value, or the field `field`, of each entity, in a list (`nil` for
/// an entity without the component).
fn get_many(lua: &Lua, index: usize) -> mlua::Result<Function> {
    lua.create_function(move |lua, (entities, field): (Table, Option<String>)| {
        let entities = entity_numbers(lua, &entities)?;
        let values = with_world(lua, |world, api| {
            let component = &api.components[index];
            let get = match (&field, &component.value) {
                (Some(name), _) => {
                    &component
                        .field(name)
                        .ok_or_else(|| component.no_field(name))?
                        .get
                }
                (None, Some(value)) => &value.get,
                (None, None) => {
                    return Err(format!(
                        "`{}.get_many` needs the field to read",
                        component.name
                    ));
                }
            };
            Ok(entities
                .iter()
                .map(|&number| {
                    ScriptValue::Number(number)
                        .entity(world)
                        .and_then(|entity| get(world, entity))
                        .unwrap_or(ScriptValue::Nil)
                })
                .collect::<Vec<_>>())
        })?;
        let values = values
            .iter()
            .map(|value| to_lua(lua, value))
            .collect::<mlua::Result<Vec<_>>>()?;
        // One lock of the virtual machine for the whole list.
        lua.create_sequence_from(values)
    })
}

/// `Component.set_many(entities, values, field?)`: sets the value, or the field `field`, of each entity to the
/// value at the same place.
fn set_many(lua: &Lua, index: usize) -> mlua::Result<Function> {
    lua.create_function(
        move |lua, (entities, values, field): (Table, Table, Option<String>)| {
            let entities = entity_numbers(lua, &entities)?;
            let mut values = values
                .sequence_values::<Value>()
                .map(|value| {
                    value
                        .map_err(|error| error.to_string())
                        .and_then(|value| from_lua(&value))
                })
                .collect::<Result<Vec<_>, _>>()
                .map_err(|problem| script_error(lua, &problem))?;
            // Missing values at the end of the list are `nil`.
            values.resize(entities.len(), ScriptValue::Nil);
            with_world(lua, |world, api| {
                let component = &api.components[index];
                for (&number, value) in entities.iter().zip(&values) {
                    let entity = ScriptValue::Number(number)
                        .entity(world)
                        .ok_or("an entity of the list no longer exists")?;
                    let result = match &field {
                        Some(name) => {
                            let field = component
                                .field(name)
                                .ok_or_else(|| component.no_field(name))?;
                            let set = field
                                .set
                                .as_ref()
                                .ok_or_else(|| component.read_only_field(name))?;
                            set(world, entity, value)
                        }
                        None => component.assign(world, entity, Assigned::Value(value)),
                    };
                    result
                        .map_err(|problem| format!("`{}.set_many`: {problem}", component.name))?;
                }
                Ok(())
            })
        },
    )
}

/// The numbers of a list of entities, read under one lock of the virtual machine.
fn entity_numbers(lua: &Lua, entities: &Table) -> mlua::Result<Vec<f64>> {
    entities
        .sequence_values::<Value>()
        .map(|value| {
            let value = value?;
            number(&value).ok_or_else(|| {
                script_error(
                    lua,
                    &format!("a list of entities holds a {}", value.type_name()),
                )
            })
        })
        .collect()
}
