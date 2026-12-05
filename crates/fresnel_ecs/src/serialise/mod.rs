//! Serialisation: the state of a world written to and read from a compact binary format, for the
//! network and the saves, and a text format, for the scenes.
//!
//! A component or resource type opts in through its `SERIALISE` constant (see
//! [`SerialiseMode`]), which gives it a stable name: the formats name each type by it. Reading
//! needs a [`TypeRegistry`], which finds each type by its name. The entities read are added to the
//! world, and the references between them are mapped to the new handles (see [`entity`]).

mod binary;
mod entity;
mod read;
mod registry;
mod text;

use std::any::Any;
use std::fmt;
use std::marker::PhantomData;

use serde::de::{DeserializeOwned, DeserializeSeed, Error as _, IgnoredAny, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

use crate::column::{Column, typed, typed_mut};

pub(crate) use self::binary::{read_binary, write_binary};
pub use self::registry::TypeRegistry;
pub(crate) use self::text::{read_text, write_text};

/// Whether the state of a world written to the binary or the text format holds a component or a
/// resource type, and under which name.
///
/// It is the value of the `SERIALISE` constant of [`Component`](crate::Component) and
/// [`Resource`](crate::Resource):
///
/// - [`NONE`](Self::NONE), the default: the formats leave the type out;
/// - [`serde`](Self::serde): the formats hold the type, through its implementations of
///   [`Serialize`] and [`Deserialize`], under the given name. The name stays the same when the
///   type is renamed or moved, so that the data written before can still be read.
///
/// The binary format does not describe itself: the type must not rely on a format that does,
/// as `#[serde(untagged)]`, `#[serde(flatten)]` or `skip_serializing_if` do.
///
/// ```
/// use fresnel_ecs::{Component, SerialiseMode};
/// use serde::{Deserialize, Serialize};
///
/// #[derive(Serialize, Deserialize)]
/// struct Health(u32);
///
/// impl Component for Health {
///     const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("health");
/// }
/// ```
pub struct SerialiseMode<T: ?Sized> {
    fns: Option<SerialiseFns>,
    /// Ties the mode to its type, without owning one.
    marker: PhantomData<fn(&T)>,
}

impl<T: ?Sized> SerialiseMode<T> {
    /// The formats leave the type out.
    pub const NONE: Self = Self {
        fns: None,
        marker: PhantomData,
    };

    /// How the formats write and read the type, or `None` if they leave it out.
    pub(crate) fn fns(&self) -> Option<SerialiseFns> {
        self.fns
    }
}

impl<T: Serialize + DeserializeOwned + Send + Sync + 'static> SerialiseMode<T> {
    /// The formats hold the type under `name`, through its implementations of [`Serialize`] and
    /// [`Deserialize`].
    ///
    /// A world holds at most one component type and one resource type under each name.
    ///
    /// # Panics
    ///
    /// Panics if `name` is empty.
    #[must_use]
    pub const fn serde(name: &'static str) -> Self {
        assert!(!name.is_empty(), "a serialised type has a name");
        Self {
            fns: Some(SerialiseFns {
                name,
                row: row::<T>,
                column: column::<T>,
                value: value::<T>,
                push: push::<T>,
                extend: extend::<T>,
                boxed: boxed::<T>,
            }),
            marker: PhantomData,
        }
    }
}

/// The functions that write and read the values of one type, which the formats call without
/// knowing it.
#[derive(Clone, Copy)]
pub(crate) struct SerialiseFns {
    /// The name of the type in the formats.
    pub(crate) name: &'static str,
    /// The value at a row of a column of the type.
    pub(crate) row: fn(&dyn Column, usize) -> &dyn erased_serde::Serialize,
    /// Every value of a column of the type, as a sequence.
    pub(crate) column: fn(&dyn Column) -> &dyn erased_serde::Serialize,
    /// A resource of the type.
    pub(crate) value: fn(&dyn Any) -> &dyn erased_serde::Serialize,
    /// Reads a value and pushes it to the end of a column of the type.
    pub(crate) push:
        fn(&mut dyn erased_serde::Deserializer<'_>, &mut dyn Column) -> ErasedResult<()>,
    /// Reads a sequence of exactly the given number of values and pushes them to the end of a
    /// column of the type.
    pub(crate) extend:
        fn(&mut dyn erased_serde::Deserializer<'_>, &mut dyn Column, usize) -> ErasedResult<()>,
    /// Reads a resource of the type.
    pub(crate) boxed:
        fn(&mut dyn erased_serde::Deserializer<'_>) -> ErasedResult<Box<dyn Any + Send + Sync>>,
}

type ErasedResult<T> = Result<T, erased_serde::Error>;

fn row<T: Serialize + 'static>(column: &dyn Column, row: usize) -> &dyn erased_serde::Serialize {
    &typed::<T>(column)[row]
}

fn column<T: Serialize + 'static>(column: &dyn Column) -> &dyn erased_serde::Serialize {
    typed::<T>(column)
}

fn value<T: Serialize + 'static>(value: &dyn Any) -> &dyn erased_serde::Serialize {
    value
        .downcast_ref::<T>()
        .expect("each resource is stored under its own type identifier")
}

fn push<T: DeserializeOwned + 'static>(
    deserializer: &mut dyn erased_serde::Deserializer<'_>,
    column: &mut dyn Column,
) -> ErasedResult<()> {
    let value = erased_serde::deserialize::<T>(deserializer)?;
    typed_mut::<T>(column).push(value);
    Ok(())
}

fn extend<T: DeserializeOwned + 'static>(
    deserializer: &mut dyn erased_serde::Deserializer<'_>,
    column: &mut dyn Column,
    count: usize,
) -> ErasedResult<()> {
    let values = typed_mut::<T>(column);
    Extend { values, count }.deserialize(deserializer)
}

fn boxed<T: DeserializeOwned + Send + Sync + 'static>(
    deserializer: &mut dyn erased_serde::Deserializer<'_>,
) -> ErasedResult<Box<dyn Any + Send + Sync>> {
    Ok(Box::new(erased_serde::deserialize::<T>(deserializer)?))
}

/// Reads a sequence of exactly `count` values to the end of a vector, without a vector in between.
///
/// The length of the sequence comes from the data: it is checked before each value is read, so
/// that data that claims too many values fails at once, even for a type that takes no byte.
struct Extend<'a, T> {
    values: &'a mut Vec<T>,
    count: usize,
}

impl<'de, T: Deserialize<'de>> DeserializeSeed<'de> for Extend<'_, T> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de, T: Deserialize<'de>> Visitor<'de> for Extend<'_, T> {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "a sequence of {} values", self.count)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        if let Some(length) = seq.size_hint()
            && length != self.count
        {
            return Err(A::Error::invalid_length(length, &self));
        }
        let before = self.values.len();
        for read in 0..self.count {
            let Some(value) = seq.next_element()? else {
                return Err(A::Error::invalid_length(read, &self));
            };
            self.values.push(value);
        }
        if seq.next_element::<IgnoredAny>()?.is_some() {
            return Err(A::Error::invalid_length(
                self.values.len() - before + 1,
                &self,
            ));
        }
        Ok(())
    }
}

/// Why the state of a world could not be written or read.
///
/// Its message says what went wrong, and where in the text for the text format.
#[derive(Debug)]
pub struct SerialiseError {
    message: String,
}

impl SerialiseError {
    pub(crate) fn new(message: impl fmt::Display) -> Self {
        Self {
            message: message.to_string(),
        }
    }
}

impl fmt::Display for SerialiseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for SerialiseError {}
