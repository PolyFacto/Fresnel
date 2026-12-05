//! The compact binary format of the state of a world, for the network and the saves, written with
//! [`postcard`].
//!
//! The data is laid out by archetype, so that each column is written in one pass:
//!
//! 1. the names of the component types, each once;
//! 2. the groups of entities that have the same components: for each group, its components, as
//!    positions in the names, and its entities, as their indices;
//! 3. the number of resources, then each resource: its name and its value;
//! 4. for each group, for each of its components, the values of its entities.
//!
//! The groups come before the resources and the values, so that the reader knows every entity
//! before it reads a value that may refer to one.

use serde::{Deserialize, Serialize, Serializer};

use crate::archetype::{Archetype, Archetypes};
use crate::component::Components;
use crate::entity::{Entities, Entity};
use crate::resource::Resources;
use crate::serialise::entity::WriteScope;
use crate::serialise::read::Reader;
use crate::serialise::registry::TypeRegistry;
use crate::serialise::{SerialiseError, SerialiseFns};

/// The postcard deserializer of a slice of bytes.
type BytesDeserializer<'de> = postcard::Deserializer<'de, postcard::de_flavors::Slice<'de>>;

/// Writes the state of the world made of the arguments to `out`, replacing what it held.
///
/// # Errors
///
/// Fails if a component or a resource fails to write itself. `out` then holds part of the state.
///
/// # Panics
///
/// Panics if a world is already being written or read on the current thread.
pub(crate) fn write_binary(
    out: &mut Vec<u8>,
    entities: &Entities,
    components: &Components,
    archetypes: &Archetypes,
    resources: &Resources,
) -> Result<(), SerialiseError> {
    out.clear();
    let _scope = WriteScope::new(entities);
    let mut names: Vec<&'static str> = Vec::new();
    let mut groups: Vec<Group<'_>> = Vec::new();
    for archetype in archetypes.as_slice() {
        if archetype.len() == 0 {
            continue;
        }
        let mut columns = Vec::new();
        for &id in archetype.components() {
            let Some(fns) = components.serialise(id) else {
                continue;
            };
            let name = names
                .iter()
                .position(|&name| name == fns.name)
                .unwrap_or_else(|| {
                    names.push(fns.name);
                    names.len() - 1
                });
            columns.push((to_u32(name), archetype.component_column_index(id), fns));
        }
        groups.push(Group { archetype, columns });
    }

    put(out, &names)?;
    put(out, &groups)?;
    let resources = resources.serialised();
    put(out, &to_u32(resources.len()))?;
    for (name, value) in resources {
        put(out, name)?;
        put(out, value)?;
    }
    for group in &groups {
        for &(_, index, fns) in &group.columns {
            put(out, (fns.column)(group.archetype.column(index)))?;
        }
    }
    Ok(())
}

/// Reads the state written by [`write_binary`] from `bytes`, and adds it to the world made of the
/// other arguments.
///
/// Returns the handles of the entities added, in the order of their indices in the data.
///
/// # Errors
///
/// Fails if `bytes` does not hold a state of a world whose types `types` knows. The world is then
/// left as it was.
///
/// # Panics
///
/// Panics as [`World::read_binary`](crate::World::read_binary) does.
pub(crate) fn read_binary(
    bytes: &[u8],
    types: &TypeRegistry,
    entities: &mut Entities,
    components: &mut Components,
    archetypes: &mut Archetypes,
    resources: &mut Resources,
) -> Result<Vec<Entity>, SerialiseError> {
    let mut de = BytesDeserializer::from_bytes(bytes);
    let names: Vec<&str> = take(&mut de)?;
    let groups: Vec<(Vec<u32>, Vec<u32>)> = take(&mut de)?;
    let ids = groups.iter().flat_map(|(_, ids)| ids).copied().collect();
    let mut reader = Reader::new(ids, types, entities, components, archetypes, resources)?;

    // The components of each group, in the order of the data, and the table they are staged in.
    let mut tables = Vec::with_capacity(groups.len());
    let mut sorted = Vec::new();
    for (positions, ids) in &groups {
        let mut columns = Vec::with_capacity(positions.len());
        for &position in positions {
            let name = names.get(position as usize).ok_or_else(|| {
                SerialiseError::new("a group names a component that is not listed")
            })?;
            columns.push(reader.component(name)?);
        }
        sorted.clear();
        sorted.extend(columns.iter().map(|&(id, _)| id));
        sorted.sort_unstable();
        if sorted.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(SerialiseError::new("a group has a component twice"));
        }
        tables.push((reader.stage_entities(ids, &sorted)?, columns));
    }

    let resource_count: u32 = take(&mut de)?;
    for _ in 0..resource_count {
        let name: &str = take(&mut de)?;
        reader.read_resource(name, &mut <dyn erased_serde::Deserializer>::erase(&mut de))?;
    }
    for ((table, columns), (_, ids)) in tables.iter().zip(&groups) {
        for &(id, fns) in columns {
            let mut erased = <dyn erased_serde::Deserializer>::erase(&mut de);
            reader.read_column(*table, id, fns, ids.len(), &mut erased)?;
        }
    }
    if !de.finalize().map_err(SerialiseError::new)?.is_empty() {
        return Err(SerialiseError::new(
            "the data goes on after the state of the world",
        ));
    }
    Ok(reader.finish())
}

/// The entities of an archetype that the data holds, and the columns of their serialised
/// components: the position of the name of the type, the index of the column, and the functions
/// of the type.
struct Group<'a> {
    archetype: &'a Archetype,
    columns: Vec<(u32, usize, SerialiseFns)>,
}

impl Serialize for Group<'_> {
    /// Writes the header of the group: the positions of the names of its components, then the
    /// indices of its entities.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let names = self.columns.iter().map(|&(name, _, _)| name);
        let ids = self
            .archetype
            .entities()
            .iter()
            .map(|entity| entity.index());
        (Iter(names), Iter(ids)).serialize(serializer)
    }
}

/// Writes the items of an iterator as a sequence.
#[derive(Clone)]
struct Iter<I>(I);

impl<I: ExactSizeIterator<Item: Serialize> + Clone> Serialize for Iter<I> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.clone())
    }
}

/// Appends `value` to `out`.
fn put<T: Serialize + ?Sized>(out: &mut Vec<u8>, value: &T) -> Result<(), SerialiseError> {
    postcard::to_io(value, &mut *out)
        .map(drop)
        .map_err(SerialiseError::new)
}

/// Reads a `T` from `de`.
fn take<'de, T: Deserialize<'de>>(de: &mut BytesDeserializer<'de>) -> Result<T, SerialiseError> {
    T::deserialize(de).map_err(SerialiseError::new)
}

/// Converts a count of the world to the `u32` the format holds it in.
///
/// # Panics
///
/// Panics if `value` does not fit in a `u32`: a world holds fewer than 2^32 entities, component
/// types and resources.
fn to_u32(value: usize) -> u32 {
    u32::try_from(value).expect("a world holds fewer than 2^32 entities and types")
}
