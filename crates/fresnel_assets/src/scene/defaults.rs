//! The default values of a saved form's fields, found without knowing its type: a field is left out of the form
//! and the form read again; if it reads, the field took its default value. Scene files leave out the fields at
//! their default value, and components added in the editor start with them.

use super::save::component_ron;
use super::value::{SceneValue, Shape, ValueStep};

/// Reads a saved form from its RON text, and gives it back as a value: a form's [`Registration`]'s `normalize`.
///
/// [`Registration`]: super::registry::Registration
pub(super) type Normalize = fn(&str) -> Result<SceneValue, String>;

/// A field of a value that its form can leave out, and the value it then takes.
struct FieldDefault {
    /// Where the field lies in the value, its name last.
    path: Vec<ValueStep>,
    value: SceneValue,
}

/// `value` without the fields at their default value, at any depth: what scene files write.
pub(super) fn without_defaults(value: &SceneValue, normalize: Normalize) -> SceneValue {
    let mut stripped = value.clone();
    for default in defaults(value, normalize) {
        if value.at(&default.path) != Some(&default.value) {
            continue;
        }
        let (name, parent) = split(&default.path);
        if let Some(fields) = stripped.at_mut(parent).and_then(SceneValue::fields_mut) {
            fields.retain(|(field, _)| *field != name);
        }
    }
    stripped
}

/// `value` with each field its form can leave out at the default value it then takes, at any depth: a blank value
/// made of zeros becomes what a new component starts from (a white tint, not a black one).
pub(super) fn with_defaults(value: &SceneValue, normalize: Normalize) -> SceneValue {
    let mut filled = value.clone();
    let mut replaced: Vec<Vec<ValueStep>> = Vec::new();
    for default in defaults(value, normalize) {
        // A field inside one already replaced took its default with it.
        if replaced
            .iter()
            .any(|parent| default.path.starts_with(parent))
        {
            continue;
        }
        if let Some(field) = filled.at_mut(&default.path) {
            *field = default.value;
            replaced.push(default.path);
        }
    }
    filled
}

/// Every field of `value`, at any depth, that its form can leave out, with the value it then takes; parents before
/// the fields inside them.
fn defaults(value: &SceneValue, normalize: Normalize) -> Vec<FieldDefault> {
    let mut found = Vec::new();
    let mut path = Vec::new();
    find_defaults(value, &mut path, normalize, &mut found);
    found
}

/// Adds to `found` the fields below `path` of `root` that its form can leave out.
fn find_defaults(
    root: &SceneValue,
    path: &mut Vec<ValueStep>,
    normalize: Normalize,
    found: &mut Vec<FieldDefault>,
) {
    let Some(node) = root.at(path) else {
        return;
    };
    for step in children(node) {
        path.push(step);
        if let ValueStep::Field(name) = step
            && let Some(default) = default_of(root, path, name, normalize)
        {
            found.push(FieldDefault {
                path: path.clone(),
                value: default,
            });
        }
        find_defaults(root, path, normalize, found);
        path.pop();
    }
}

/// The value the field `name` at `path` of `root` takes when left out, if its form can leave it out.
fn default_of(
    root: &SceneValue,
    path: &[ValueStep],
    name: &str,
    normalize: Normalize,
) -> Option<SceneValue> {
    let mut without = root.clone();
    let (_, parent) = split(path);
    without
        .at_mut(parent)?
        .fields_mut()?
        .retain(|(field, _)| *field != name);
    let text = component_ron(&without).ok()?;
    normalize(&text).ok()?.at(path).cloned()
}

/// The steps from `node` to each value it holds.
fn children(node: &SceneValue) -> Vec<ValueStep> {
    let of_shape = |shape: &Shape| match shape {
        Shape::Unit => Vec::new(),
        Shape::Newtype(_) => vec![ValueStep::Inner],
        Shape::Tuple(values) => (0..values.len()).map(ValueStep::Element).collect(),
        Shape::Fields(fields) => fields
            .iter()
            .map(|(name, _)| ValueStep::Field(name))
            .collect(),
    };
    match node {
        SceneValue::Option(Some(_)) => vec![ValueStep::Inner],
        SceneValue::Seq(values) | SceneValue::Tuple(values) => {
            (0..values.len()).map(ValueStep::Element).collect()
        }
        SceneValue::Map(entries) => (0..entries.len()).map(ValueStep::Entry).collect(),
        SceneValue::Struct { shape, .. } | SceneValue::Variant { shape, .. } => of_shape(shape),
        _ => Vec::new(),
    }
}

/// A field's path split into its name and the path of the value holding it.
fn split(path: &[ValueStep]) -> (&'static str, &[ValueStep]) {
    match path.split_last() {
        Some((ValueStep::Field(name), parent)) => (name, parent),
        _ => unreachable!("default values are found for fields only"),
    }
}

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};

    use super::*;
    use crate::scene::value::{BlankForm, Number, blank, capture};

    #[derive(Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Light {
        #[serde(default = "white")]
        color: Color,
        intensity_lm: f32,
        #[serde(default)]
        casts_shadows: bool,
    }

    #[derive(Serialize, Deserialize, PartialEq, Clone, Copy)]
    #[serde(deny_unknown_fields)]
    struct Color {
        red: f32,
        green: f32,
        #[serde(default)]
        blue: f32,
    }

    fn white() -> Color {
        Color {
            red: 1.0,
            green: 1.0,
            blue: 1.0,
        }
    }

    fn normalize(text: &str) -> Result<SceneValue, String> {
        let light: Light = ron::from_str(text).map_err(|error| error.to_string())?;
        capture(&light).map_err(|error| error.to_string())
    }

    fn text(value: &SceneValue) -> String {
        component_ron(value).expect("written")
    }

    #[test]
    fn fields_at_their_default_are_left_out_at_any_depth() {
        let white_light = capture(&Light {
            color: white(),
            intensity_lm: 800.0,
            casts_shadows: false,
        })
        .expect("captured");
        assert_eq!(
            text(&without_defaults(&white_light, normalize)),
            "(\n    intensity_lm: 800.0,\n)"
        );

        let red_light = capture(&Light {
            color: Color {
                red: 1.0,
                green: 0.2,
                blue: 0.0,
            },
            intensity_lm: 800.0,
            casts_shadows: true,
        })
        .expect("captured");
        assert_eq!(
            text(&without_defaults(&red_light, normalize)),
            "(\n    color: (\n        red: 1.0,\n        green: 0.2,\n    ),\n    intensity_lm: 800.0,\n    \
             casts_shadows: true,\n)"
        );
    }

    #[test]
    fn a_blank_value_takes_its_fields_defaults() {
        let zeros = capture(&blank::<Light>(BlankForm::Empty).expect("blank")).expect("captured");
        let blank = with_defaults(&zeros, normalize);
        assert_eq!(
            blank.at(&[ValueStep::Field("color"), ValueStep::Field("green")]),
            Some(&SceneValue::Number(Number::F32(1.0))),
            "white, not black"
        );
        assert_eq!(
            blank.at(&[ValueStep::Field("intensity_lm")]),
            Some(&SceneValue::Number(Number::F32(0.0)))
        );
    }
}
