//! Libraries as scripts reach them: a global table of functions, each called with the world lent to the scripts.

use mlua::{Lua, Table, Value, Variadic};

use super::context::{script_error, with_world};
use super::convert::{fields, from_lua, to_lua};
use crate::library::{Arguments, Library, LibraryFunction};

/// The global table of `library`, read-only: its functions, by name.
///
/// # Errors
///
/// An error of the virtual machine if it lacks memory.
pub(crate) fn library_table(lua: &Lua, library: &'static Library) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    for function in library.functions {
        table.raw_set(function.name, library_function(lua, library, function)?)?;
    }
    table.set_readonly(true);
    Ok(table)
}

/// `function` of `library` as scripts call it: its arguments converted, then called with the world.
fn library_function(
    lua: &Lua,
    library: &'static Library,
    function: &'static LibraryFunction,
) -> mlua::Result<mlua::Function> {
    lua.create_function(move |lua, values: Variadic<Value>| {
        let name = |problem: String| format!("`{}.{}`: {problem}", library.name, function.name);
        let arguments = arguments(&values).map_err(|problem| script_error(lua, &name(problem)))?;
        let result = with_world(lua, |world, _| {
            (function.call)(world, &arguments).map_err(name)
        })?;
        to_lua(lua, &result)
    })
}

/// What a script gave a library's function: plain values, and a table of fields given last as its options (an
/// empty table is no options).
fn arguments(values: &[Value]) -> Result<Arguments, String> {
    let mut plain = Vec::with_capacity(values.len());
    let mut options = Vec::new();
    for (index, value) in values.iter().enumerate() {
        let is_last = index + 1 == values.len();
        match value {
            Value::Table(table) if is_last && is_fields(table) => options = fields(table)?,
            value => plain.push(
                from_lua(value).map_err(|problem| format!("argument {}: {problem}", index + 1))?,
            ),
        }
    }
    Ok(Arguments::new(plain, options))
}

/// Whether `table` is a table of fields rather than a list: it has no first element.
fn is_fields(table: &Table) -> bool {
    table.raw_len() == 0
}
