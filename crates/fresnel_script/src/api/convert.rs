//! Values between Luau and the engine: [`ScriptValue`]s to and from Luau's.

use fresnel_core::math::Vec3;
use mlua::{Lua, Table, Value, Vector};

use crate::value::{ScriptValue, entity_number};

/// `value` as Luau sees it.
///
/// # Errors
///
/// An error of the virtual machine if it lacks memory.
pub(crate) fn to_lua(lua: &Lua, value: &ScriptValue) -> mlua::Result<Value> {
    Ok(match value {
        ScriptValue::Nil => Value::Nil,
        &ScriptValue::Boolean(boolean) => Value::Boolean(boolean),
        &ScriptValue::Number(number) => Value::Number(number),
        ScriptValue::String(text) => Value::String(lua.create_string(text)?),
        &ScriptValue::Vector(vector) => Value::Vector(Vector::new(vector.x, vector.y, vector.z)),
        &ScriptValue::Entity(entity) => Value::Number(entity_number(entity)),
        ScriptValue::List(values) => {
            let list = lua.create_table_with_capacity(values.len(), 0)?;
            for value in values {
                list.raw_push(to_lua(lua, value)?)?;
            }
            Value::Table(list)
        }
    })
}

/// The plain value a script gave: no function, userdata, or table of fields (a list is one).
///
/// # Errors
///
/// What the script gave instead, worded for it.
pub(crate) fn from_lua(value: &Value) -> Result<ScriptValue, String> {
    match value {
        Value::Nil => Ok(ScriptValue::Nil),
        &Value::Boolean(boolean) => Ok(ScriptValue::Boolean(boolean)),
        // Luau's numbers are all `f64`; an integer only comes from Rust.
        &Value::Integer(integer) => Ok(ScriptValue::Number(integer as f64)),
        &Value::Number(number) => Ok(ScriptValue::Number(number)),
        Value::String(text) => text
            .to_str()
            .map(|text| ScriptValue::String(text.to_owned()))
            .map_err(|_| "a text that is not UTF-8".to_owned()),
        Value::Vector(vector) => Ok(ScriptValue::Vector(Vec3::new(
            vector.x(),
            vector.y(),
            vector.z(),
        ))),
        Value::Table(table) => list(table),
        other => Err(format!(
            "a {} where a plain value is expected",
            other.type_name()
        )),
    }
}

/// The fields of `table`, by name, sorted: what a script gives as an event's fields or a component's.
///
/// # Errors
///
/// A key that is not a name, or a value that is not plain.
pub(crate) fn fields(table: &Table) -> Result<Vec<(String, ScriptValue)>, String> {
    let mut fields = Vec::new();
    for pair in table.pairs::<Value, Value>() {
        let (key, value) = pair.map_err(|error| error.to_string())?;
        let Value::String(name) = &key else {
            return Err(format!("a table of fields has a {} key", key.type_name()));
        };
        let name = name
            .to_str()
            .map_err(|_| "a field's name is not UTF-8".to_owned())?
            .to_owned();
        let value = from_lua(&value).map_err(|problem| format!("field `{name}`: {problem}"))?;
        fields.push((name, value));
    }
    fields.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
    Ok(fields)
}

/// The values of `table`, a list (an array without holes), in order.
fn list(table: &Table) -> Result<ScriptValue, String> {
    let length = table.raw_len();
    let mut count = 0;
    let mut values = Vec::with_capacity(length);
    for pair in table.pairs::<Value, Value>() {
        pair.map_err(|error| error.to_string())?;
        count += 1;
    }
    if count != length {
        return Err("a table of fields where a value or a list is expected".to_owned());
    }
    for index in 1..=length {
        let value: Value = table.raw_get(index).map_err(|error| error.to_string())?;
        values.push(from_lua(&value)?);
    }
    Ok(ScriptValue::List(values))
}
