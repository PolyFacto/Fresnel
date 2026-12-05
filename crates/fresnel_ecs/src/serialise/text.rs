//! The text format of the state of a world, for the scenes, written in
//! [RON](https://github.com/ron-rs/ron).
//!
//! The text is easy to read and to compare in Git: the resources come sorted by name, then the
//! entities sorted by index, each with its components sorted by name, one value per line or block:
//!
//! ```ron
//! (
//!     resources: {
//!         "time": (
//!             tick: 42,
//!         ),
//!     },
//!     entities: {
//!         0: {
//!             "position": (
//!                 x: 1.0,
//!                 y: 2.0,
//!             ),
//!             "target": (Some(1)),
//!         },
//!         1: {
//!             "position": (
//!                 x: 3.0,
//!                 y: 0.0,
//!             ),
//!         },
//!     },
//! )
//! ```
//!
//! Reading goes over the text twice: once to know every entity, so that each gets its handle
//! before any value that may refer to it is read, then once to read the values.

use std::fmt;

use ron::ser::PrettyConfig;
use serde::de::{DeserializeSeed, Error as _, IgnoredAny, MapAccess, Visitor};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::archetype::{Archetype, Archetypes};
use crate::component::Components;
use crate::entity::{Entities, Entity};
use crate::resource::Resources;
use crate::serialise::entity::WriteScope;
use crate::serialise::read::Reader;
use crate::serialise::registry::TypeRegistry;
use crate::serialise::{SerialiseError, SerialiseFns};

/// The name of the struct that holds the state, which the text does not show.
const STATE: &str = "World";

/// The field of the state that holds the resources.
const RESOURCES: &str = "resources";

/// The field of the state that holds the entities.
const ENTITIES: &str = "entities";

/// The fields of the state, in the order they are written.
const FIELDS: &[&str] = &[RESOURCES, ENTITIES];

/// What the map of the entities holds, for the error messages.
const ENTITIES_EXPECTING: &str = "a map of the entities by index";

/// The serialised components of an archetype, sorted by name: the name, the index of the column,
/// and the functions of the type.
type Layout = Vec<(&'static str, usize, SerialiseFns)>;

/// Writes the state of the world made of the arguments as text.
///
/// # Errors
///
/// Fails if a component or a resource fails to write itself.
///
/// # Panics
///
/// Panics if a world is already being written or read on the current thread.
pub(crate) fn write_text(
    entities: &Entities,
    components: &Components,
    archetypes: &Archetypes,
    resources: &Resources,
) -> Result<String, SerialiseError> {
    let _scope = WriteScope::new(entities);
    let layouts: Vec<Layout> = archetypes
        .as_slice()
        .iter()
        .map(|archetype| {
            let mut layout: Layout = archetype
                .components()
                .iter()
                .filter_map(|&id| {
                    let fns = components.serialise(id)?;
                    Some((fns.name, archetype.component_column_index(id), fns))
                })
                .collect();
            layout.sort_unstable_by_key(|&(name, _, _)| name);
            layout
        })
        .collect();
    let state = State {
        resources: resources.serialised(),
        entities: EntitiesText {
            entities,
            archetypes,
            layouts: &layouts,
        },
    };
    // The same line ends on every system, so that Git sees no change between them.
    let config = PrettyConfig::new().new_line("\n");
    ron::ser::to_string_pretty(&state, config).map_err(SerialiseError::new)
}

/// The state of a world, as the text shows it.
struct State<'a> {
    resources: Vec<(&'static str, &'a dyn erased_serde::Serialize)>,
    entities: EntitiesText<'a>,
}

impl Serialize for State<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct(STATE, FIELDS.len())?;
        state.serialize_field(RESOURCES, &ResourcesText(&self.resources))?;
        state.serialize_field(ENTITIES, &self.entities)?;
        state.end()
    }
}

/// The resources, sorted by name.
struct ResourcesText<'a>(&'a [(&'static str, &'a dyn erased_serde::Serialize)]);

impl Serialize for ResourcesText<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().copied())
    }
}

/// The living entities, sorted by index.
struct EntitiesText<'a> {
    entities: &'a Entities,
    archetypes: &'a Archetypes,
    layouts: &'a [Layout],
}

impl Serialize for EntitiesText<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.entities.iter().map(|(entity, location)| {
            let entity_text = EntityText {
                archetype: self.archetypes.get(location.archetype()),
                row: location.row(),
                layout: &self.layouts[location.archetype()],
            };
            (entity.index(), entity_text)
        }))
    }
}

/// The serialised components of one entity, sorted by name.
struct EntityText<'a> {
    archetype: &'a Archetype,
    row: usize,
    layout: &'a Layout,
}

impl Serialize for EntityText<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(
            self.layout.iter().map(|&(name, index, fns)| {
                (name, (fns.row)(self.archetype.column(index), self.row))
            }),
        )
    }
}

/// Reads the state written by [`write_text`] from `text`, and adds it to the world made of the
/// other arguments.
///
/// Returns the handles of the entities added, in the order of their indices in the data.
///
/// # Errors
///
/// Fails if `text` does not hold a state of a world whose types `types` knows. The world is then
/// left as it was.
///
/// # Panics
///
/// Panics as [`World::read_text`](crate::World::read_text) does.
pub(crate) fn read_text(
    text: &str,
    types: &TypeRegistry,
    entities: &mut Entities,
    components: &mut Components,
    archetypes: &mut Archetypes,
    resources: &mut Resources,
) -> Result<Vec<Entity>, SerialiseError> {
    let mut ids = Vec::new();
    parse(text, &mut CollectIds(&mut ids))?;
    let mut reader = Reader::new(ids, types, entities, components, archetypes, resources)?;
    parse(text, &mut ReadValues(&mut reader))?;
    Ok(reader.finish())
}

/// Goes over the state in `text` with `pass`.
fn parse<P: Pass>(text: &str, pass: &mut P) -> Result<(), SerialiseError> {
    let mut de = ron::Deserializer::from_str(text).map_err(SerialiseError::new)?;
    let result = de
        .deserialize_struct(STATE, FIELDS, StateVisitor(pass))
        .and_then(|()| de.end());
    result.map_err(|error| SerialiseError::new(de.span_error(error)))
}

/// What one pass over the text does with the resources and the entities.
trait Pass {
    /// Goes over the resources, the next value of `map`.
    fn resources<'de, A: MapAccess<'de>>(&mut self, map: &mut A) -> Result<(), A::Error>;

    /// Goes over the entities, the next value of `map`.
    fn entities<'de, A: MapAccess<'de>>(&mut self, map: &mut A) -> Result<(), A::Error>;
}

/// The fields of the state.
#[derive(Deserialize)]
#[serde(field_identifier, rename_all = "snake_case")]
enum Field {
    Resources,
    Entities,
}

/// Goes over the fields of the state, each at most once, in any order.
struct StateVisitor<'p, P>(&'p mut P);

impl<'de, P: Pass> Visitor<'de> for StateVisitor<'_, P> {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("the state of a world")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let (mut resources, mut entities) = (false, false);
        while let Some(field) = map.next_key::<Field>()? {
            let (seen, name) = match field {
                Field::Resources => (&mut resources, RESOURCES),
                Field::Entities => (&mut entities, ENTITIES),
            };
            if std::mem::replace(seen, true) {
                return Err(A::Error::duplicate_field(name));
            }
            match field {
                Field::Resources => self.0.resources(&mut map)?,
                Field::Entities => self.0.entities(&mut map)?,
            }
        }
        Ok(())
    }
}

/// The first pass: collects the index of every entity.
struct CollectIds<'a>(&'a mut Vec<u32>);

impl Pass for CollectIds<'_> {
    fn resources<'de, A: MapAccess<'de>>(&mut self, map: &mut A) -> Result<(), A::Error> {
        map.next_value::<IgnoredAny>().map(drop)
    }

    fn entities<'de, A: MapAccess<'de>>(&mut self, map: &mut A) -> Result<(), A::Error> {
        map.next_value_seed(MapSeed(&mut *self.0))
    }
}

/// The second pass: reads every value.
struct ReadValues<'r, 'a>(&'r mut Reader<'a>);

impl Pass for ReadValues<'_, '_> {
    fn resources<'de, A: MapAccess<'de>>(&mut self, map: &mut A) -> Result<(), A::Error> {
        map.next_value_seed(MapSeed(ResourceValues(&mut *self.0)))
    }

    fn entities<'de, A: MapAccess<'de>>(&mut self, map: &mut A) -> Result<(), A::Error> {
        map.next_value_seed(MapSeed(EntityValues(&mut *self.0)))
    }
}

/// What to do with each entry of a map of the text.
trait Entries {
    /// What the map holds, for the error messages.
    const EXPECTING: &'static str;

    /// Goes over the next entry of `map`.
    ///
    /// Returns `false` once there is no entry left.
    fn entry<'de, A: MapAccess<'de>>(&mut self, map: &mut A) -> Result<bool, A::Error>;
}

/// Goes over a map of the text, entry by entry.
struct MapSeed<E>(E);

impl<'de, E: Entries> DeserializeSeed<'de> for MapSeed<E> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_map(self)
    }
}

impl<'de, E: Entries> Visitor<'de> for MapSeed<E> {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(E::EXPECTING)
    }

    fn visit_map<A: MapAccess<'de>>(mut self, mut map: A) -> Result<(), A::Error> {
        while self.0.entry(&mut map)? {}
        Ok(())
    }
}

impl Entries for &mut Vec<u32> {
    const EXPECTING: &'static str = ENTITIES_EXPECTING;

    fn entry<'de, A: MapAccess<'de>>(&mut self, map: &mut A) -> Result<bool, A::Error> {
        let Some(id) = map.next_key::<u32>()? else {
            return Ok(false);
        };
        map.next_value::<IgnoredAny>()?;
        self.push(id);
        Ok(true)
    }
}

/// Reads the resources, by name.
struct ResourceValues<'r, 'a>(&'r mut Reader<'a>);

impl Entries for ResourceValues<'_, '_> {
    const EXPECTING: &'static str = "a map of the resources by name";

    fn entry<'de, A: MapAccess<'de>>(&mut self, map: &mut A) -> Result<bool, A::Error> {
        let Some(name) = map.next_key::<String>()? else {
            return Ok(false);
        };
        map.next_value_seed(Value(
            |deserializer: &mut dyn erased_serde::Deserializer<'de>| {
                self.0.read_resource(&name, deserializer)
            },
        ))?;
        Ok(true)
    }
}

/// Reads the entities, by index.
struct EntityValues<'r, 'a>(&'r mut Reader<'a>);

impl Entries for EntityValues<'_, '_> {
    const EXPECTING: &'static str = ENTITIES_EXPECTING;

    fn entry<'de, A: MapAccess<'de>>(&mut self, map: &mut A) -> Result<bool, A::Error> {
        let Some(id) = map.next_key::<u32>()? else {
            return Ok(false);
        };
        self.0.begin_entity(id).map_err(A::Error::custom)?;
        map.next_value_seed(MapSeed(ComponentValues(&mut *self.0)))?;
        self.0.end_entity().map_err(A::Error::custom)?;
        Ok(true)
    }
}

/// Reads the components of an entity, by name.
struct ComponentValues<'r, 'a>(&'r mut Reader<'a>);

impl Entries for ComponentValues<'_, '_> {
    const EXPECTING: &'static str = "a map of the components by name";

    fn entry<'de, A: MapAccess<'de>>(&mut self, map: &mut A) -> Result<bool, A::Error> {
        let Some(name) = map.next_key::<String>()? else {
            return Ok(false);
        };
        map.next_value_seed(Value(
            |deserializer: &mut dyn erased_serde::Deserializer<'de>| {
                self.0.read_component(&name, deserializer)
            },
        ))?;
        Ok(true)
    }
}

/// Reads one value through a function that does not know the format.
struct Value<F>(F);

impl<'de, F> DeserializeSeed<'de> for Value<F>
where
    F: FnOnce(&mut dyn erased_serde::Deserializer<'de>) -> Result<(), SerialiseError>,
{
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        let mut erased = <dyn erased_serde::Deserializer>::erase(deserializer);
        (self.0)(&mut erased).map_err(D::Error::custom)
    }
}
