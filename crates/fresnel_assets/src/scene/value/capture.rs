//! Taking a saved form's [`SceneValue`] from its [`Serialize`] implementation: a serializer that builds the tree
//! of the calls it receives.

use std::fmt::{self, Display};

use serde::ser::{
    self, SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant, SerializeTuple,
    SerializeTupleStruct, SerializeTupleVariant,
};
use serde::{Serialize, Serializer};

use super::{Number, SceneValue, Shape};

/// The tree of values `value` serializes as.
///
/// # Errors
///
/// [`CaptureError`] if `value` fails to serialize, or serializes a number the tree does not hold (128 bits).
pub(crate) fn capture<T: Serialize + ?Sized>(value: &T) -> Result<SceneValue, CaptureError> {
    value.serialize(Capture)
}

/// Why a value cannot be taken as a [`SceneValue`].
#[derive(Debug)]
pub(crate) struct CaptureError(String);

impl Display for CaptureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CaptureError {}

impl ser::Error for CaptureError {
    fn custom<T: Display>(message: T) -> Self {
        Self(message.to_string())
    }
}

/// The serializer building the tree.
struct Capture;

/// What gathered values make once all are in.
#[derive(Clone, Copy)]
enum Container {
    Seq,
    Tuple,
    Struct(&'static str),
    Variant {
        enum_name: &'static str,
        index: u32,
        variant: &'static str,
    },
}

impl Container {
    /// The value of this container holding `shape`: a list or a tuple holds values by position only.
    fn make(self, shape: Shape) -> SceneValue {
        match (self, shape) {
            (Self::Seq, Shape::Tuple(values)) => SceneValue::Seq(values),
            (Self::Tuple, Shape::Tuple(values)) => SceneValue::Tuple(values),
            (Self::Struct(name), shape) => SceneValue::Struct { name, shape },
            (
                Self::Variant {
                    enum_name,
                    index,
                    variant,
                },
                shape,
            ) => SceneValue::Variant {
                enum_name,
                index,
                variant,
                shape,
            },
            (Self::Seq | Self::Tuple, _) => {
                unreachable!("lists and tuples gather values by position")
            }
        }
    }
}

/// Values gathered by position: a list, a tuple, a struct or a variant of values by position.
struct Elements {
    values: Vec<SceneValue>,
    container: Container,
}

/// Fields gathered by name: a struct or a variant of values by name.
struct Fields {
    fields: Vec<(&'static str, SceneValue)>,
    container: Container,
}

/// Entries gathered: a map.
struct Entries {
    entries: Vec<(SceneValue, SceneValue)>,
    /// The key of the entry whose value comes next.
    key: Option<SceneValue>,
}

fn number(value: Number) -> Result<SceneValue, CaptureError> {
    Ok(SceneValue::Number(value))
}

impl Serializer for Capture {
    type Ok = SceneValue;
    type Error = CaptureError;
    type SerializeSeq = Elements;
    type SerializeTuple = Elements;
    type SerializeTupleStruct = Elements;
    type SerializeTupleVariant = Elements;
    type SerializeMap = Entries;
    type SerializeStruct = Fields;
    type SerializeStructVariant = Fields;

    fn serialize_bool(self, value: bool) -> Result<SceneValue, CaptureError> {
        Ok(SceneValue::Bool(value))
    }

    fn serialize_i8(self, value: i8) -> Result<SceneValue, CaptureError> {
        number(Number::I8(value))
    }

    fn serialize_i16(self, value: i16) -> Result<SceneValue, CaptureError> {
        number(Number::I16(value))
    }

    fn serialize_i32(self, value: i32) -> Result<SceneValue, CaptureError> {
        number(Number::I32(value))
    }

    fn serialize_i64(self, value: i64) -> Result<SceneValue, CaptureError> {
        number(Number::I64(value))
    }

    fn serialize_u8(self, value: u8) -> Result<SceneValue, CaptureError> {
        number(Number::U8(value))
    }

    fn serialize_u16(self, value: u16) -> Result<SceneValue, CaptureError> {
        number(Number::U16(value))
    }

    fn serialize_u32(self, value: u32) -> Result<SceneValue, CaptureError> {
        number(Number::U32(value))
    }

    fn serialize_u64(self, value: u64) -> Result<SceneValue, CaptureError> {
        number(Number::U64(value))
    }

    fn serialize_f32(self, value: f32) -> Result<SceneValue, CaptureError> {
        number(Number::F32(value))
    }

    fn serialize_f64(self, value: f64) -> Result<SceneValue, CaptureError> {
        number(Number::F64(value))
    }

    fn serialize_char(self, value: char) -> Result<SceneValue, CaptureError> {
        Ok(SceneValue::Char(value))
    }

    fn serialize_str(self, value: &str) -> Result<SceneValue, CaptureError> {
        Ok(SceneValue::String(value.to_owned()))
    }

    fn serialize_bytes(self, value: &[u8]) -> Result<SceneValue, CaptureError> {
        Ok(SceneValue::Bytes(value.to_owned()))
    }

    fn serialize_none(self) -> Result<SceneValue, CaptureError> {
        Ok(SceneValue::Option(None))
    }

    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<SceneValue, CaptureError> {
        Ok(SceneValue::Option(Some(Box::new(capture(value)?))))
    }

    fn serialize_unit(self) -> Result<SceneValue, CaptureError> {
        Ok(SceneValue::Unit)
    }

    fn serialize_unit_struct(self, name: &'static str) -> Result<SceneValue, CaptureError> {
        Ok(SceneValue::Struct {
            name,
            shape: Shape::Unit,
        })
    }

    fn serialize_unit_variant(
        self,
        enum_name: &'static str,
        index: u32,
        variant: &'static str,
    ) -> Result<SceneValue, CaptureError> {
        Ok(SceneValue::Variant {
            enum_name,
            index,
            variant,
            shape: Shape::Unit,
        })
    }

    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        name: &'static str,
        value: &T,
    ) -> Result<SceneValue, CaptureError> {
        Ok(SceneValue::Struct {
            name,
            shape: Shape::Newtype(Box::new(capture(value)?)),
        })
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        enum_name: &'static str,
        index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<SceneValue, CaptureError> {
        Ok(SceneValue::Variant {
            enum_name,
            index,
            variant,
            shape: Shape::Newtype(Box::new(capture(value)?)),
        })
    }

    fn serialize_seq(self, length: Option<usize>) -> Result<Self::SerializeSeq, CaptureError> {
        Ok(Elements {
            values: Vec::with_capacity(length.unwrap_or_default()),
            container: Container::Seq,
        })
    }

    fn serialize_tuple(self, length: usize) -> Result<Self::SerializeTuple, CaptureError> {
        Ok(Elements {
            values: Vec::with_capacity(length),
            container: Container::Tuple,
        })
    }

    fn serialize_tuple_struct(
        self,
        name: &'static str,
        length: usize,
    ) -> Result<Self::SerializeTupleStruct, CaptureError> {
        Ok(Elements {
            values: Vec::with_capacity(length),
            container: Container::Struct(name),
        })
    }

    fn serialize_tuple_variant(
        self,
        enum_name: &'static str,
        index: u32,
        variant: &'static str,
        length: usize,
    ) -> Result<Self::SerializeTupleVariant, CaptureError> {
        Ok(Elements {
            values: Vec::with_capacity(length),
            container: Container::Variant {
                enum_name,
                index,
                variant,
            },
        })
    }

    fn serialize_map(self, length: Option<usize>) -> Result<Entries, CaptureError> {
        Ok(Entries {
            entries: Vec::with_capacity(length.unwrap_or_default()),
            key: None,
        })
    }

    fn serialize_struct(
        self,
        name: &'static str,
        length: usize,
    ) -> Result<Self::SerializeStruct, CaptureError> {
        Ok(Fields {
            fields: Vec::with_capacity(length),
            container: Container::Struct(name),
        })
    }

    fn serialize_struct_variant(
        self,
        enum_name: &'static str,
        index: u32,
        variant: &'static str,
        length: usize,
    ) -> Result<Self::SerializeStructVariant, CaptureError> {
        Ok(Fields {
            fields: Vec::with_capacity(length),
            container: Container::Variant {
                enum_name,
                index,
                variant,
            },
        })
    }

    fn serialize_i128(self, _: i128) -> Result<SceneValue, CaptureError> {
        Err(ser::Error::custom("128-bit numbers are not held in scenes"))
    }

    fn serialize_u128(self, _: u128) -> Result<SceneValue, CaptureError> {
        Err(ser::Error::custom("128-bit numbers are not held in scenes"))
    }
}

impl Elements {
    fn push<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), CaptureError> {
        self.values.push(capture(value)?);
        Ok(())
    }

    fn finish(self) -> SceneValue {
        self.container.make(Shape::Tuple(self.values))
    }
}

impl SerializeSeq for Elements {
    type Ok = SceneValue;
    type Error = CaptureError;

    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), CaptureError> {
        self.push(value)
    }

    fn end(self) -> Result<SceneValue, CaptureError> {
        Ok(self.finish())
    }
}

impl SerializeTuple for Elements {
    type Ok = SceneValue;
    type Error = CaptureError;

    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), CaptureError> {
        self.push(value)
    }

    fn end(self) -> Result<SceneValue, CaptureError> {
        Ok(self.finish())
    }
}

impl SerializeTupleStruct for Elements {
    type Ok = SceneValue;
    type Error = CaptureError;

    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), CaptureError> {
        self.push(value)
    }

    fn end(self) -> Result<SceneValue, CaptureError> {
        Ok(self.finish())
    }
}

impl SerializeTupleVariant for Elements {
    type Ok = SceneValue;
    type Error = CaptureError;

    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), CaptureError> {
        self.push(value)
    }

    fn end(self) -> Result<SceneValue, CaptureError> {
        Ok(self.finish())
    }
}

impl SerializeMap for Entries {
    type Ok = SceneValue;
    type Error = CaptureError;

    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), CaptureError> {
        self.key = Some(capture(key)?);
        Ok(())
    }

    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), CaptureError> {
        let key = self
            .key
            .take()
            .ok_or_else(|| ser::Error::custom("a map's value came before its key"))?;
        self.entries.push((key, capture(value)?));
        Ok(())
    }

    fn end(self) -> Result<SceneValue, CaptureError> {
        Ok(SceneValue::Map(self.entries))
    }
}

impl Fields {
    fn push<T: Serialize + ?Sized>(
        &mut self,
        name: &'static str,
        value: &T,
    ) -> Result<(), CaptureError> {
        self.fields.push((name, capture(value)?));
        Ok(())
    }

    fn finish(self) -> SceneValue {
        self.container.make(Shape::Fields(self.fields))
    }
}

impl SerializeStruct for Fields {
    type Ok = SceneValue;
    type Error = CaptureError;

    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        name: &'static str,
        value: &T,
    ) -> Result<(), CaptureError> {
        self.push(name, value)
    }

    fn end(self) -> Result<SceneValue, CaptureError> {
        Ok(self.finish())
    }
}

impl SerializeStructVariant for Fields {
    type Ok = SceneValue;
    type Error = CaptureError;

    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        name: &'static str,
        value: &T,
    ) -> Result<(), CaptureError> {
        self.push(name, value)
    }

    fn end(self) -> Result<SceneValue, CaptureError> {
        Ok(self.finish())
    }
}
