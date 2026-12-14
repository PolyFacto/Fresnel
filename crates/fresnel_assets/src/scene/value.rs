//! A component's saved form as a tree of values, for tools that change components without knowing their types:
//! the editor's inspector reads and edits it, the scene writer leaves out the fields at their default value.
//!
//! The tree follows `serde`'s data model: written back through `serde` ([`Serialize`]), it gives exactly the RON
//! text the saved form itself gives.

mod blank;
mod capture;

use serde::ser::{
    SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant, SerializeTuple,
    SerializeTupleStruct, SerializeTupleVariant,
};
use serde::{Serialize, Serializer};

pub use blank::BlankForm;
pub(crate) use blank::blank;
pub(crate) use capture::capture;

/// A component's saved form ([`SceneComponent::Saved`](super::SceneComponent::Saved)), or a part of it, as a tree
/// of values: what [`SceneRegistry::value`](super::SceneRegistry::value) gives and
/// [`set_component`](super::set_component) takes.
///
/// Its structure is `serde`'s: a struct keeps its name and its fields' names, in their declared order, an enum value
/// its variant. Written back ([`Serialize`]), it is exactly the saved form it was taken from.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum SceneValue {
    /// `true` or `false`.
    Bool(bool),
    /// A number, of the type the form declares.
    Number(Number),
    /// One character.
    Char(char),
    /// A text: a name, a virtual path.
    String(String),
    /// Raw bytes.
    Bytes(Vec<u8>),
    /// An optional value: `None`, or `Some` of a value.
    Option(Option<Box<SceneValue>>),
    /// `()`.
    Unit,
    /// A struct, named, of one of the shapes structs take.
    Struct {
        /// The struct's name in the code: files do not write it.
        name: &'static str,
        /// What it holds.
        shape: Shape,
    },
    /// A variant of an enum, of one of the shapes variants take.
    Variant {
        /// The enum's name.
        enum_name: &'static str,
        /// The variant's index among the enum's variants.
        index: u32,
        /// The variant's name.
        variant: &'static str,
        /// What it holds.
        shape: Shape,
    },
    /// A list, of any length: a `Vec`.
    Seq(Vec<SceneValue>),
    /// A tuple, of a fixed length.
    Tuple(Vec<SceneValue>),
    /// Keys and their values, in order.
    Map(Vec<(SceneValue, SceneValue)>),
}

/// What a struct, or an enum's variant, holds.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// Nothing: `struct Marker;`.
    Unit,
    /// One value: `struct Meters(f32);`.
    Newtype(Box<SceneValue>),
    /// Values by position: `struct Point(f32, f32);`.
    Tuple(Vec<SceneValue>),
    /// Values by name, in their declared order: `struct Light { color: Color, range_m: f32 }`.
    Fields(Vec<(&'static str, SceneValue)>),
}

/// A number, of the type the saved form declares.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(missing_docs, reason = "each variant is the Rust type it names")]
pub enum Number {
    I8(i8),
    I16(i16),
    I32(i32),
    I64(i64),
    U8(u8),
    U16(u16),
    U32(u32),
    U64(u64),
    F32(f32),
    F64(f64),
}

/// One step down a [`SceneValue`]: [`SceneValue::at`] follows a path of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ValueStep {
    /// The field of this name, in a struct or a variant.
    Field(&'static str),
    /// The value at this position, in a list, a tuple, or a struct or variant of values by position.
    Element(usize),
    /// The value of the entry at this position, in a map.
    Entry(usize),
    /// The value inside: of `Some`, of a struct or a variant holding one value.
    Inner,
}

impl Number {
    /// The number as an `f64`: exact for every integer the editor handles (up to 2⁵³) and every `f32`.
    #[must_use]
    #[allow(
        clippy::cast_precision_loss,
        reason = "integers beyond 2^53 are not edited as numbers of a scene"
    )]
    pub fn as_f64(self) -> f64 {
        match self {
            Self::I8(value) => f64::from(value),
            Self::I16(value) => f64::from(value),
            Self::I32(value) => f64::from(value),
            Self::I64(value) => value as f64,
            Self::U8(value) => f64::from(value),
            Self::U16(value) => f64::from(value),
            Self::U32(value) => f64::from(value),
            Self::U64(value) => value as f64,
            Self::F32(value) => f64::from(value),
            Self::F64(value) => value,
        }
    }

    /// `value` as a number of the same type: rounded to the nearest integer and kept within the type's range for
    /// an integer, rounded to the nearest `f32` for an `f32`.
    #[must_use]
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Rust's float to integer casts saturate at the type's bounds: the clamping wanted"
    )]
    pub fn with_f64(self, value: f64) -> Self {
        let integer = value.round();
        match self {
            Self::I8(_) => Self::I8(integer as i8),
            Self::I16(_) => Self::I16(integer as i16),
            Self::I32(_) => Self::I32(integer as i32),
            Self::I64(_) => Self::I64(integer as i64),
            Self::U8(_) => Self::U8(integer as u8),
            Self::U16(_) => Self::U16(integer as u16),
            Self::U32(_) => Self::U32(integer as u32),
            Self::U64(_) => Self::U64(integer as u64),
            Self::F32(_) => Self::F32(value as f32),
            Self::F64(_) => Self::F64(value),
        }
    }

    /// Whether the number is an integer type.
    #[must_use]
    pub fn is_integer(self) -> bool {
        !matches!(self, Self::F32(_) | Self::F64(_))
    }

    /// The smallest and largest values of the number's type, as `f64`.
    #[must_use]
    #[allow(
        clippy::cast_precision_loss,
        reason = "the bounds of 64-bit integers only limit an editor's widget"
    )]
    pub fn bounds(self) -> (f64, f64) {
        match self {
            Self::I8(_) => (f64::from(i8::MIN), f64::from(i8::MAX)),
            Self::I16(_) => (f64::from(i16::MIN), f64::from(i16::MAX)),
            Self::I32(_) => (f64::from(i32::MIN), f64::from(i32::MAX)),
            Self::I64(_) => (i64::MIN as f64, i64::MAX as f64),
            Self::U8(_) => (0.0, f64::from(u8::MAX)),
            Self::U16(_) => (0.0, f64::from(u16::MAX)),
            Self::U32(_) => (0.0, f64::from(u32::MAX)),
            Self::U64(_) => (0.0, u64::MAX as f64),
            Self::F32(_) => (f64::from(f32::MIN), f64::from(f32::MAX)),
            Self::F64(_) => (f64::MIN, f64::MAX),
        }
    }
}

impl Shape {
    /// The value one `step` down, if the shape holds one there.
    fn at(&self, step: ValueStep) -> Option<&SceneValue> {
        match (self, step) {
            (Self::Newtype(inner), ValueStep::Inner) => Some(inner),
            (Self::Tuple(values), ValueStep::Element(index)) => values.get(index),
            (Self::Fields(fields), ValueStep::Field(name)) => fields
                .iter()
                .find(|(field, _)| *field == name)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    fn at_mut(&mut self, step: ValueStep) -> Option<&mut SceneValue> {
        match (self, step) {
            (Self::Newtype(inner), ValueStep::Inner) => Some(inner),
            (Self::Tuple(values), ValueStep::Element(index)) => values.get_mut(index),
            (Self::Fields(fields), ValueStep::Field(name)) => fields
                .iter_mut()
                .find(|(field, _)| *field == name)
                .map(|(_, value)| value),
            _ => None,
        }
    }
}

impl SceneValue {
    /// The tree `value` serializes as: a saved form, or a part of it, made in code rather than read from a world,
    /// such as the value a field of the editor's inspector starts from.
    ///
    /// # Errors
    ///
    /// Why it cannot be taken: `value` fails to serialize, or serializes a number of 128 bits.
    pub fn of<T: Serialize + ?Sized>(value: &T) -> Result<Self, String> {
        capture(value).map_err(|error| error.to_string())
    }

    /// The value at `path` down this one; itself for an empty path.
    #[must_use]
    pub fn at(&self, path: &[ValueStep]) -> Option<&Self> {
        path.iter().try_fold(self, |value, &step| value.step(step))
    }

    /// The value at `path` down this one, to change; itself for an empty path.
    pub fn at_mut(&mut self, path: &[ValueStep]) -> Option<&mut Self> {
        path.iter()
            .try_fold(self, |value, &step| value.step_mut(step))
    }

    /// The fields of a struct, or of a variant, holding values by name.
    #[must_use]
    pub fn fields(&self) -> Option<&[(&'static str, Self)]> {
        match self {
            Self::Struct {
                shape: Shape::Fields(fields),
                ..
            }
            | Self::Variant {
                shape: Shape::Fields(fields),
                ..
            } => Some(fields),
            _ => None,
        }
    }

    /// The fields of a struct, or of a variant, holding values by name, to change.
    pub(crate) fn fields_mut(&mut self) -> Option<&mut Vec<(&'static str, Self)>> {
        match self {
            Self::Struct {
                shape: Shape::Fields(fields),
                ..
            }
            | Self::Variant {
                shape: Shape::Fields(fields),
                ..
            } => Some(fields),
            _ => None,
        }
    }

    fn step(&self, step: ValueStep) -> Option<&Self> {
        match (self, step) {
            (Self::Option(Some(inner)), ValueStep::Inner) => Some(inner),
            (Self::Seq(values) | Self::Tuple(values), ValueStep::Element(index)) => {
                values.get(index)
            }
            (Self::Map(entries), ValueStep::Entry(index)) => {
                entries.get(index).map(|(_, value)| value)
            }
            (Self::Struct { shape, .. } | Self::Variant { shape, .. }, _) => shape.at(step),
            _ => None,
        }
    }

    fn step_mut(&mut self, step: ValueStep) -> Option<&mut Self> {
        match (self, step) {
            (Self::Option(Some(inner)), ValueStep::Inner) => Some(inner),
            (Self::Seq(values) | Self::Tuple(values), ValueStep::Element(index)) => {
                values.get_mut(index)
            }
            (Self::Map(entries), ValueStep::Entry(index)) => {
                entries.get_mut(index).map(|(_, value)| value)
            }
            (Self::Struct { shape, .. } | Self::Variant { shape, .. }, _) => shape.at_mut(step),
            _ => None,
        }
    }
}

impl Serialize for Number {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match *self {
            Self::I8(value) => serializer.serialize_i8(value),
            Self::I16(value) => serializer.serialize_i16(value),
            Self::I32(value) => serializer.serialize_i32(value),
            Self::I64(value) => serializer.serialize_i64(value),
            Self::U8(value) => serializer.serialize_u8(value),
            Self::U16(value) => serializer.serialize_u16(value),
            Self::U32(value) => serializer.serialize_u32(value),
            Self::U64(value) => serializer.serialize_u64(value),
            Self::F32(value) => serializer.serialize_f32(value),
            Self::F64(value) => serializer.serialize_f64(value),
        }
    }
}

/// Makes exactly the calls the saved form it was taken from made: the same RON text.
impl Serialize for SceneValue {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Bool(value) => serializer.serialize_bool(*value),
            Self::Number(number) => number.serialize(serializer),
            Self::Char(value) => serializer.serialize_char(*value),
            Self::String(value) => serializer.serialize_str(value),
            Self::Bytes(value) => serializer.serialize_bytes(value),
            Self::Option(None) => serializer.serialize_none(),
            Self::Option(Some(inner)) => serializer.serialize_some(inner),
            Self::Unit => serializer.serialize_unit(),
            Self::Struct { name, shape } => serialize_struct(serializer, name, shape),
            Self::Variant {
                enum_name,
                index,
                variant,
                shape,
            } => serialize_variant(serializer, enum_name, *index, variant, shape),
            Self::Seq(values) => {
                let mut seq = serializer.serialize_seq(Some(values.len()))?;
                for value in values {
                    seq.serialize_element(value)?;
                }
                seq.end()
            }
            Self::Tuple(values) => {
                let mut tuple = serializer.serialize_tuple(values.len())?;
                for value in values {
                    tuple.serialize_element(value)?;
                }
                tuple.end()
            }
            Self::Map(entries) => {
                let mut map = serializer.serialize_map(Some(entries.len()))?;
                for (key, value) in entries {
                    map.serialize_entry(key, value)?;
                }
                map.end()
            }
        }
    }
}

fn serialize_struct<S: Serializer>(
    serializer: S,
    name: &'static str,
    shape: &Shape,
) -> Result<S::Ok, S::Error> {
    match shape {
        Shape::Unit => serializer.serialize_unit_struct(name),
        Shape::Newtype(inner) => serializer.serialize_newtype_struct(name, inner),
        Shape::Tuple(values) => {
            let mut tuple = serializer.serialize_tuple_struct(name, values.len())?;
            for value in values {
                tuple.serialize_field(value)?;
            }
            tuple.end()
        }
        Shape::Fields(fields) => {
            let mut fields_out = serializer.serialize_struct(name, fields.len())?;
            for (field, value) in fields {
                fields_out.serialize_field(field, value)?;
            }
            fields_out.end()
        }
    }
}

fn serialize_variant<S: Serializer>(
    serializer: S,
    enum_name: &'static str,
    index: u32,
    variant: &'static str,
    shape: &Shape,
) -> Result<S::Ok, S::Error> {
    match shape {
        Shape::Unit => serializer.serialize_unit_variant(enum_name, index, variant),
        Shape::Newtype(inner) => {
            serializer.serialize_newtype_variant(enum_name, index, variant, inner)
        }
        Shape::Tuple(values) => {
            let mut tuple =
                serializer.serialize_tuple_variant(enum_name, index, variant, values.len())?;
            for value in values {
                tuple.serialize_field(value)?;
            }
            tuple.end()
        }
        Shape::Fields(fields) => {
            let mut fields_out =
                serializer.serialize_struct_variant(enum_name, index, variant, fields.len())?;
            for (field, value) in fields {
                fields_out.serialize_field(field, value)?;
            }
            fields_out.end()
        }
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;
    use crate::scene::component_ron_options;
    use crate::scene::save::component_ron;

    #[derive(Serialize, Deserialize)]
    struct Color {
        red: f32,
        green: f32,
        blue: f32,
    }

    #[derive(Serialize, Deserialize)]
    enum Mood {
        Calm,
        Angry(u8),
        Lost { since_s: f64 },
    }

    #[derive(Serialize, Deserialize)]
    struct Everything {
        color: Color,
        point: (f32, f32, f32),
        tags: Vec<String>,
        moods: Vec<Mood>,
        maybe: Option<i16>,
        meters: Meters,
        marker: Marker,
        letter: char,
        is_lit: bool,
    }

    #[derive(Serialize, Deserialize)]
    struct Meters(f32);

    #[derive(Serialize, Deserialize)]
    struct Marker;

    fn everything() -> Everything {
        Everything {
            color: Color {
                red: 1.0,
                green: 0.5,
                blue: 0.25,
            },
            point: (1.0, -2.0, 3.5),
            tags: vec!["torch".to_owned(), "lit".to_owned()],
            moods: vec![Mood::Calm, Mood::Angry(3), Mood::Lost { since_s: 2.5 }],
            maybe: Some(-4),
            meters: Meters(7.0),
            marker: Marker,
            letter: 'é',
            is_lit: true,
        }
    }

    #[test]
    fn a_value_written_back_is_the_saved_form_it_was_taken_from() {
        let saved = everything();
        let value = capture(&saved).expect("every shape is captured");
        assert_eq!(
            component_ron(&value).expect("written"),
            component_ron(&saved).expect("written")
        );
    }

    #[test]
    fn values_are_reached_by_path() {
        let value = capture(&everything()).expect("captured");
        assert_eq!(
            value.at(&[ValueStep::Field("color"), ValueStep::Field("green")]),
            Some(&SceneValue::Number(Number::F32(0.5)))
        );
        assert_eq!(
            value.at(&[ValueStep::Field("point"), ValueStep::Element(2)]),
            Some(&SceneValue::Number(Number::F32(3.5)))
        );
        assert_eq!(
            value.at(&[
                ValueStep::Field("moods"),
                ValueStep::Element(1),
                ValueStep::Inner
            ]),
            Some(&SceneValue::Number(Number::U8(3)))
        );
        assert_eq!(
            value.at(&[ValueStep::Field("maybe"), ValueStep::Inner]),
            Some(&SceneValue::Number(Number::I16(-4)))
        );
        assert_eq!(value.at(&[ValueStep::Field("colour")]), None);

        let mut value = value;
        *value
            .at_mut(&[ValueStep::Field("meters"), ValueStep::Inner])
            .expect("a newtype's value") = SceneValue::Number(Number::F32(9.0));
        let Ok(Everything { meters, .. }) =
            component_ron_options().from_str(&component_ron(&value).expect("written"))
        else {
            panic!("the changed value reads back");
        };
        assert!((meters.0 - 9.0).abs() < f32::EPSILON);
    }

    #[test]
    fn an_optional_value_is_written_alone_and_read_with_or_without_some() {
        let text = component_ron(&everything()).expect("written");
        assert!(text.contains("maybe: -4,"), "{text}");
        for written in [text.clone(), text.replace("maybe: -4,", "maybe: Some(-4),")] {
            let read: Everything = component_ron_options()
                .from_str(&written)
                .expect("reads back");
            assert_eq!(read.maybe, Some(-4));
        }
        let read: Everything = component_ron_options()
            .from_str(&text.replace("maybe: -4,", "maybe: None,"))
            .expect("reads back");
        assert_eq!(read.maybe, None);
    }

    #[test]
    fn numbers_keep_their_type_through_f64() {
        assert_eq!(Number::U8(3).with_f64(300.0), Number::U8(u8::MAX));
        assert_eq!(Number::U8(3).with_f64(-2.0), Number::U8(0));
        assert_eq!(Number::I32(0).with_f64(2.6), Number::I32(3));
        assert_eq!(Number::F32(0.0).with_f64(0.25), Number::F32(0.25));
        assert!((Number::U16(40).as_f64() - 40.0).abs() < f64::EPSILON);
        assert!(Number::I64(0).is_integer());
        assert!(!Number::F64(0.0).is_integer());
        assert_eq!(Number::U8(0).bounds(), (0.0, 255.0));
    }
}
