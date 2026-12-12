//! A saved form's blank value: what a component added in the editor starts from. A deserializer answers each
//! value the form asks for with zero, `false`, an empty text, the first variant of an enum, every field of a
//! struct; the form's own checks then accept it or not.

use std::fmt::{self, Display};

use serde::de::value::StrDeserializer;
use serde::de::{
    self, DeserializeOwned, DeserializeSeed, Deserializer, EnumAccess, IntoDeserializer, MapAccess,
    SeqAccess, VariantAccess, Visitor,
};

/// How blank a blank value is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlankForm {
    /// Lists and maps empty, options `None`: what a new component starts from.
    Empty,
    /// Lists and maps holding one blank element, options `Some` blank value: what a new element of a list, or a
    /// value set in an option, starts from.
    Filled,
}

impl BlankForm {
    /// How many elements a list or a map holds.
    fn elements(self) -> usize {
        match self {
            Self::Empty => 0,
            Self::Filled => 1,
        }
    }
}

/// The blank value of `T`, as `form` says.
///
/// # Errors
///
/// [`BlankError`] if `T` refuses it: a value its checks reject, a form that cannot be told from its requests.
pub(crate) fn blank<T: DeserializeOwned>(form: BlankForm) -> Result<T, BlankError> {
    T::deserialize(Blank(form))
}

/// Why a type has no blank value.
#[derive(Debug)]
pub(crate) struct BlankError(String);

impl Display for BlankError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BlankError {}

impl de::Error for BlankError {
    fn custom<T: Display>(message: T) -> Self {
        Self(message.to_string())
    }
}

/// The deserializer answering with blank values.
#[derive(Clone, Copy)]
struct Blank(BlankForm);

/// The elements of a blank list, tuple or map, or the fields of a blank struct, given in turn.
struct Elements<'k> {
    form: BlankForm,
    /// How many are left to give.
    left: usize,
    /// The keys of a struct's fields, in order: `None` for a list, a tuple or a map.
    keys: Option<&'k [&'static str]>,
}

impl<'k> Elements<'k> {
    fn new(form: BlankForm, count: usize) -> Self {
        Self {
            form,
            left: count,
            keys: None,
        }
    }

    fn of_fields(form: BlankForm, fields: &'k [&'static str]) -> Self {
        Self {
            form,
            left: fields.len(),
            keys: Some(fields),
        }
    }
}

macro_rules! blank_numbers {
    ($($deserialize:ident => $visit:ident($zero:expr)),* $(,)?) => {
        $(
            fn $deserialize<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BlankError> {
                visitor.$visit($zero)
            }
        )*
    };
}

impl<'de> Deserializer<'de> for Blank {
    type Error = BlankError;

    blank_numbers! {
        deserialize_i8 => visit_i8(0),
        deserialize_i16 => visit_i16(0),
        deserialize_i32 => visit_i32(0),
        deserialize_i64 => visit_i64(0),
        deserialize_u8 => visit_u8(0),
        deserialize_u16 => visit_u16(0),
        deserialize_u32 => visit_u32(0),
        deserialize_u64 => visit_u64(0),
        deserialize_f32 => visit_f32(0.0),
        deserialize_f64 => visit_f64(0.0),
    }

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BlankError> {
        visitor.visit_unit()
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BlankError> {
        visitor.visit_bool(false)
    }

    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BlankError> {
        visitor.visit_char(' ')
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BlankError> {
        visitor.visit_str("")
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BlankError> {
        visitor.visit_string(String::new())
    }

    fn deserialize_bytes<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BlankError> {
        visitor.visit_bytes(&[])
    }

    fn deserialize_byte_buf<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BlankError> {
        visitor.visit_byte_buf(Vec::new())
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BlankError> {
        match self.0 {
            BlankForm::Empty => visitor.visit_none(),
            BlankForm::Filled => visitor.visit_some(self),
        }
    }

    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BlankError> {
        visitor.visit_unit()
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        visitor: V,
    ) -> Result<V::Value, BlankError> {
        visitor.visit_unit()
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        visitor: V,
    ) -> Result<V::Value, BlankError> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BlankError> {
        visitor.visit_seq(Elements::new(self.0, self.0.elements()))
    }

    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        length: usize,
        visitor: V,
    ) -> Result<V::Value, BlankError> {
        visitor.visit_seq(Elements::new(self.0, length))
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        length: usize,
        visitor: V,
    ) -> Result<V::Value, BlankError> {
        visitor.visit_seq(Elements::new(self.0, length))
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BlankError> {
        visitor.visit_map(Elements::new(self.0, self.0.elements()))
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, BlankError> {
        visitor.visit_map(Elements::of_fields(self.0, fields))
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, BlankError> {
        let first = variants
            .first()
            .ok_or_else(|| de::Error::custom("an enum without variants has no blank value"))?;
        visitor.visit_enum(FirstVariant {
            form: self.0,
            name: first,
        })
    }

    fn deserialize_identifier<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BlankError> {
        visitor.visit_str("")
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BlankError> {
        visitor.visit_unit()
    }
}

impl<'de> SeqAccess<'de> for Elements<'_> {
    type Error = BlankError;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, BlankError> {
        if self.left == 0 {
            return Ok(None);
        }
        self.left -= 1;
        seed.deserialize(Blank(self.form)).map(Some)
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.left)
    }
}

impl<'de> MapAccess<'de> for Elements<'_> {
    type Error = BlankError;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, BlankError> {
        if self.left == 0 {
            return Ok(None);
        }
        self.left -= 1;
        match self.keys {
            Some(keys) => {
                let key = keys[keys.len() - self.left - 1];
                let key: StrDeserializer<'_, BlankError> = key.into_deserializer();
                seed.deserialize(key).map(Some)
            }
            None => seed.deserialize(Blank(self.form)).map(Some),
        }
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(
        &mut self,
        seed: V,
    ) -> Result<V::Value, BlankError> {
        seed.deserialize(Blank(self.form))
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.left)
    }
}

/// An enum's first variant, holding blank values.
struct FirstVariant {
    form: BlankForm,
    name: &'static str,
}

impl<'de> EnumAccess<'de> for FirstVariant {
    type Error = BlankError;
    type Variant = Blank;

    fn variant_seed<V: DeserializeSeed<'de>>(
        self,
        seed: V,
    ) -> Result<(V::Value, Blank), BlankError> {
        let name: StrDeserializer<'_, BlankError> = self.name.into_deserializer();
        Ok((seed.deserialize(name)?, Blank(self.form)))
    }
}

impl<'de> VariantAccess<'de> for Blank {
    type Error = BlankError;

    fn unit_variant(self) -> Result<(), BlankError> {
        Ok(())
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(
        self,
        seed: T,
    ) -> Result<T::Value, BlankError> {
        seed.deserialize(self)
    }

    fn tuple_variant<V: Visitor<'de>>(
        self,
        length: usize,
        visitor: V,
    ) -> Result<V::Value, BlankError> {
        visitor.visit_seq(Elements::new(self.0, length))
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, BlankError> {
        visitor.visit_map(Elements::of_fields(self.0, fields))
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;
    use crate::VirtualPath;
    use crate::scene::value::{Number, SceneValue, ValueStep, capture};

    #[derive(Deserialize, serde::Serialize)]
    #[serde(deny_unknown_fields)]
    struct Lamp {
        path: VirtualPath,
        color: (f32, f32, f32),
        tags: Vec<String>,
        mood: Mood,
        maybe: Option<u8>,
        #[serde(default = "two")]
        defaulted: u8,
    }

    #[derive(Deserialize, serde::Serialize)]
    enum Mood {
        Calm { level: u8 },
        Angry,
    }

    fn two() -> u8 {
        2
    }

    #[derive(Deserialize, Debug)]
    #[serde(try_from = "u8")]
    struct Positive(#[allow(dead_code, reason = "only read")] u8);

    impl TryFrom<u8> for Positive {
        type Error = String;

        fn try_from(value: u8) -> Result<Self, String> {
            if value == 0 {
                Err("zero is not positive".to_owned())
            } else {
                Ok(Self(value))
            }
        }
    }

    #[test]
    fn a_blank_value_holds_zeros_empty_lists_and_every_field() {
        let lamp: Lamp = blank(BlankForm::Empty).expect("a lamp can be blank");
        let value = capture(&lamp).expect("captured");
        assert_eq!(
            value.at(&[ValueStep::Field("path")]),
            Some(&SceneValue::String(String::new()))
        );
        assert_eq!(
            value.at(&[ValueStep::Field("color"), ValueStep::Element(1)]),
            Some(&SceneValue::Number(Number::F32(0.0)))
        );
        assert_eq!(
            value.at(&[ValueStep::Field("tags")]),
            Some(&SceneValue::Seq(Vec::new()))
        );
        assert_eq!(
            value.at(&[ValueStep::Field("mood"), ValueStep::Field("level")]),
            Some(&SceneValue::Number(Number::U8(0)))
        );
        assert_eq!(
            value.at(&[ValueStep::Field("maybe")]),
            Some(&SceneValue::Option(None))
        );
        assert_eq!(
            value.at(&[ValueStep::Field("defaulted")]),
            Some(&SceneValue::Number(Number::U8(0)))
        );
    }

    #[test]
    fn a_filled_blank_value_holds_one_element_and_some_value() {
        let lamp: Lamp = blank(BlankForm::Filled).expect("a lamp can be blank");
        let value = capture(&lamp).expect("captured");
        assert_eq!(
            value.at(&[ValueStep::Field("tags"), ValueStep::Element(0)]),
            Some(&SceneValue::String(String::new()))
        );
        assert_eq!(
            value.at(&[ValueStep::Field("maybe"), ValueStep::Inner]),
            Some(&SceneValue::Number(Number::U8(0)))
        );
    }

    #[test]
    fn a_form_refusing_its_blank_value_has_none() {
        let refused = blank::<Positive>(BlankForm::Empty).expect_err("zero is refused");
        assert_eq!(refused.to_string(), "zero is not positive");
    }
}
