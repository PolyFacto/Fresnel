//! The widgets of a component's fields, picked from their values: a number is dragged, `(red, green, blue)` is a
//! color, a tuple of numbers a vector, a list shows its elements, an enum's variant its name; the unit comes from the
//! field's name. Hints refine a field ([`InspectorHints`]): its range, the value an option starts from, the variants
//! an enum picks among. With several entities selected, the first one's values show, a field
//! whose values differ is marked, and a change sets the field of each.

use std::ops::RangeInclusive;

use egui::color_picker::{Alpha, color_edit_button_rgba};
use egui::{CollapsingHeader, ComboBox, DragValue, Id, Rgba, Slider, TextEdit, Ui};
use fresnel_assets::{
    BlankForm, Number, SceneRegistry, SceneValue, Shape, ValueStep, VirtualFileSystem,
};

use crate::document::files_ending_with;
use crate::hints::{FieldHint, InspectorHints};

/// Units read from the end of a field's name, and how they show: `range_m` is in meters.
const UNIT_SUFFIXES: [(&str, &str); 7] = [
    ("_deg", "°"),
    ("_k", "K"),
    ("_m", "m"),
    ("_lm", "lm"),
    ("_lux", "lx"),
    ("_nits", "nits"),
    ("_s", "s"),
];
/// The fields of a color, in order.
const COLOR_CHANNELS: [&str; 3] = ["red", "green", "blue"];
/// The names of a vector's values, in order.
const AXES: [&str; 4] = ["x", "y", "z", "w"];
/// How many values a tuple of numbers holds to show as a vector.
const VECTOR_LENGTHS: RangeInclusive<usize> = 2..=4;
/// How fast a value changes as it is dragged: this share of its size (or of 1, for a small one) per point.
const DRAG_SHARE_PER_POINT: f64 = 0.01;
/// How fast an angle changes as it is dragged, in degrees per point.
const DEGREES_PER_POINT: f64 = 0.5;
/// How fast an integer changes as it is dragged, per point.
const INTEGER_PER_POINT: f64 = 0.1;
/// The decimals a number shows at most: tenths of a millimeter.
const MAX_DECIMALS: usize = 4;
/// What a field whose values differ between the selected entities shows before its widget.
const MIXED_MARK: &str = "≠";

/// A change of the shown components' values that a widget asks for.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct FieldEdit {
    /// Where the value changed lies in the component's.
    pub(super) path: Vec<ValueStep>,
    pub(super) op: ValueOp,
    /// Whether the change belongs to a gesture going on (a value dragged): the following changes of the same value
    /// make one step of the history with it.
    pub(super) is_gesture: bool,
}

/// How a value changes.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum ValueOp {
    /// It becomes this value.
    Set(SceneValue),
    /// The list gets this element at its end.
    Push(SceneValue),
    /// The list loses its element at this position.
    Remove(usize),
}

impl ValueOp {
    /// Changes the value at `path` of `value`, if it has one there of the right kind.
    pub(super) fn apply(&self, value: &mut SceneValue, path: &[ValueStep]) {
        let Some(target) = value.at_mut(path) else {
            return;
        };
        match (self, target) {
            (Self::Set(new), target) => *target = new.clone(),
            (Self::Push(element), SceneValue::Seq(elements)) => elements.push(element.clone()),
            (Self::Remove(index), SceneValue::Seq(elements)) if *index < elements.len() => {
                elements.remove(*index);
            }
            _ => {}
        }
    }
}

/// One component of the selected entities, shown.
pub(super) struct Fields<'a> {
    /// Its scene name.
    pub(super) component: &'static str,
    /// Its value for each selected entity, the first shown: never empty.
    pub(super) values: &'a [SceneValue],
    pub(super) hints: &'a InspectorHints,
    pub(super) registry: &'a SceneRegistry,
    /// The game's content, where assets are picked.
    pub(super) files: Option<&'a VirtualFileSystem>,
}

impl Fields<'_> {
    /// Shows the component's fields in `ui`; adds the changes asked for to `edits`.
    pub(super) fn show(&self, ui: &mut Ui, edits: &mut Vec<FieldEdit>) {
        let mut path = Vec::new();
        let value = &self.values[0];
        match value.fields() {
            Some(named) => self.named(ui, &mut path, named, edits),
            None if is_inline(value) => self.entry(ui, &mut path, "", value, edits),
            // The component's own section is the value's.
            None => self.nested(ui, &mut path, value, edits),
        }
    }

    /// Whether the selected entities' values at `path` differ.
    fn is_mixed(&self, path: &[ValueStep]) -> bool {
        let first = self.values[0].at(path);
        self.values[1..].iter().any(|value| value.at(path) != first)
    }

    /// The hint of the field at `path`: its fields' names, joined by `.`.
    fn hint(&self, path: &[ValueStep]) -> Option<&FieldHint> {
        let names: Vec<&str> = path
            .iter()
            .filter_map(|step| match step {
                ValueStep::Field(name) => Some(*name),
                _ => None,
            })
            .collect();
        self.hints.get(self.component, &names.join("."))
    }

    /// What a new value at `path` starts from: an element added to a list, a value set in an option.
    fn prototype(&self, path: &[ValueStep]) -> Option<SceneValue> {
        let filled = self
            .registry
            .blank(self.component, BlankForm::Filled)?
            .ok()?;
        // The filled blank value holds one element in each list and map.
        let first: Vec<ValueStep> = path
            .iter()
            .map(|step| match step {
                ValueStep::Element(_) => ValueStep::Element(0),
                ValueStep::Entry(_) => ValueStep::Entry(0),
                other => *other,
            })
            .collect();
        filled.at(&first).cloned()
    }

    /// Each of `named` fields, at `path`.
    fn named(
        &self,
        ui: &mut Ui,
        path: &mut Vec<ValueStep>,
        named: &[(&'static str, SceneValue)],
        edits: &mut Vec<FieldEdit>,
    ) {
        for (name, value) in named {
            path.push(ValueStep::Field(name));
            self.entry(ui, path, &label_of(name), value, edits);
            path.pop();
        }
    }

    /// `value`, at `path`, under `label`: on one row if it fits there, in a section of its own otherwise.
    fn entry(
        &self,
        ui: &mut Ui,
        path: &mut Vec<ValueStep>,
        label: &str,
        value: &SceneValue,
        edits: &mut Vec<FieldEdit>,
    ) {
        if is_inline(value) {
            ui.horizontal_wrapped(|ui| {
                if !label.is_empty() {
                    ui.label(label);
                }
                self.mixed_mark(ui, path);
                self.inline(ui, path, value, edits);
            });
        } else {
            CollapsingHeader::new(label)
                .id_salt(("editor.inspector", self.component, path.clone()))
                .default_open(true)
                .show(ui, |ui| {
                    self.mixed_mark(ui, path);
                    self.nested(ui, path, value, edits);
                });
        }
    }

    fn mixed_mark(&self, ui: &mut Ui, path: &[ValueStep]) {
        if self.is_mixed(path) {
            ui.weak(MIXED_MARK)
                .on_hover_text("The selected entities' values differ: a change sets them all");
        }
    }

    /// A value that fits on a row.
    fn inline(
        &self,
        ui: &mut Ui,
        path: &mut Vec<ValueStep>,
        value: &SceneValue,
        edits: &mut Vec<FieldEdit>,
    ) {
        if let Some(rgb) = color_of(value) {
            self.color(ui, path, value, rgb, edits);
            return;
        }
        if let Some(elements) = vector_of(value) {
            for (index, (axis, element)) in AXES.iter().zip(elements).enumerate() {
                ui.weak(*axis);
                path.push(ValueStep::Element(index));
                if let SceneValue::Number(number) = element {
                    self.number(ui, path, *number, None, edits);
                }
                path.pop();
            }
            return;
        }
        match value {
            SceneValue::Bool(is_set) => {
                let mut is_set = *is_set;
                if ui.checkbox(&mut is_set, "").changed() {
                    edits.push(set(path, SceneValue::Bool(is_set), false));
                }
            }
            SceneValue::Number(number) => self.number(ui, path, *number, None, edits),
            SceneValue::String(text) => self.text(ui, path, text, edits),
            SceneValue::Option(inner) => self.option(ui, path, inner.as_deref(), edits),
            SceneValue::Struct {
                shape: Shape::Newtype(inner),
                ..
            } => {
                path.push(ValueStep::Inner);
                self.inline(ui, path, inner, edits);
                path.pop();
            }
            SceneValue::Variant {
                variant,
                shape: Shape::Unit,
                ..
            } => self.variant(ui, path, variant, edits),
            SceneValue::Struct { name, .. } => {
                ui.weak(*name);
            }
            SceneValue::Char(character) => {
                ui.weak(character.to_string());
            }
            SceneValue::Bytes(bytes) => {
                ui.weak(format!("{} bytes", bytes.len()));
            }
            _ => {
                ui.weak("()");
            }
        }
    }

    /// A value holding others, in its own section.
    fn nested(
        &self,
        ui: &mut Ui,
        path: &mut Vec<ValueStep>,
        value: &SceneValue,
        edits: &mut Vec<FieldEdit>,
    ) {
        match value {
            SceneValue::Struct { shape, .. } => self.shape(ui, path, shape, edits),
            SceneValue::Variant { variant, shape, .. } => {
                self.variant(ui, path, variant, edits);
                self.shape(ui, path, shape, edits);
            }
            SceneValue::Tuple(elements) => self.elements(ui, path, elements, edits),
            SceneValue::Option(inner) => {
                self.option(ui, path, inner.as_deref(), edits);
            }
            SceneValue::Seq(elements) => self.list(ui, path, elements, edits),
            SceneValue::Map(entries) => {
                for (index, (key, value)) in entries.iter().enumerate() {
                    path.push(ValueStep::Entry(index));
                    self.entry(ui, path, &key_label(key, index), value, edits);
                    path.pop();
                }
            }
            _ => self.inline(ui, path, value, edits),
        }
    }

    fn shape(
        &self,
        ui: &mut Ui,
        path: &mut Vec<ValueStep>,
        shape: &Shape,
        edits: &mut Vec<FieldEdit>,
    ) {
        match shape {
            Shape::Unit => {}
            Shape::Newtype(inner) => {
                path.push(ValueStep::Inner);
                self.entry(ui, path, "", inner, edits);
                path.pop();
            }
            Shape::Tuple(elements) => self.elements(ui, path, elements, edits),
            Shape::Fields(named) => self.named(ui, path, named, edits),
        }
    }

    /// Values by position, each under its position.
    fn elements(
        &self,
        ui: &mut Ui,
        path: &mut Vec<ValueStep>,
        elements: &[SceneValue],
        edits: &mut Vec<FieldEdit>,
    ) {
        for (index, element) in elements.iter().enumerate() {
            path.push(ValueStep::Element(index));
            self.entry(ui, path, &index.to_string(), element, edits);
            path.pop();
        }
    }

    /// A list: its elements, each removable, and a button adding one, a copy of the last.
    fn list(
        &self,
        ui: &mut Ui,
        path: &mut Vec<ValueStep>,
        elements: &[SceneValue],
        edits: &mut Vec<FieldEdit>,
    ) {
        for (index, element) in elements.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui
                    .small_button("−")
                    .on_hover_text("Remove this element")
                    .clicked()
                {
                    edits.push(FieldEdit {
                        path: path.clone(),
                        op: ValueOp::Remove(index),
                        is_gesture: false,
                    });
                }
                path.push(ValueStep::Element(index));
                if is_inline(element) {
                    self.inline(ui, path, element, edits);
                } else {
                    ui.vertical(|ui| self.nested(ui, path, element, edits));
                }
                path.pop();
            });
        }
        let new = elements.last().cloned().or_else(|| {
            path.push(ValueStep::Element(0));
            let prototype = self.prototype(path);
            path.pop();
            prototype
        });
        if let Some(new) = new
            && ui
                .small_button("+")
                .on_hover_text("Add an element")
                .clicked()
        {
            edits.push(FieldEdit {
                path: path.clone(),
                op: ValueOp::Push(new),
                is_gesture: false,
            });
        }
    }

    /// An enum's `variant`, at `path`: its name, or a list of the variants its hint gives to pick from.
    fn variant(&self, ui: &mut Ui, path: &[ValueStep], variant: &str, edits: &mut Vec<FieldEdit>) {
        let choices = self.hint(path).map_or(&[][..], |hint| &hint.choices);
        if choices.is_empty() {
            ui.label(variant);
            return;
        }
        ComboBox::from_id_salt(("editor.inspector.variant", self.component, path))
            .selected_text(variant)
            .show_ui(ui, |ui| {
                for choice in choices {
                    let SceneValue::Variant { variant: name, .. } = choice else {
                        continue;
                    };
                    if ui.selectable_label(*name == variant, *name).clicked() && *name != variant {
                        edits.push(set(path, choice.clone(), false));
                    }
                }
            });
    }

    /// An option: a box set when it holds a value, starting from its hint's value if any, and the value.
    fn option(
        &self,
        ui: &mut Ui,
        path: &mut Vec<ValueStep>,
        inner: Option<&SceneValue>,
        edits: &mut Vec<FieldEdit>,
    ) {
        let mut is_set = inner.is_some();
        if ui.checkbox(&mut is_set, "").changed() {
            let new = if is_set {
                let starts_at = self.hint(path).and_then(|hint| hint.starts_at.clone());
                path.push(ValueStep::Inner);
                let prototype = starts_at.or_else(|| self.prototype(path));
                path.pop();
                prototype.map(|value| SceneValue::Option(Some(Box::new(value))))
            } else {
                Some(SceneValue::Option(None))
            };
            if let Some(new) = new {
                edits.push(set(path, new, false));
            }
        }
        if let Some(inner) = inner {
            path.push(ValueStep::Inner);
            if is_inline(inner) {
                self.inline(ui, path, inner, edits);
            } else {
                self.nested(ui, path, inner, edits);
            }
            path.pop();
        }
    }

    /// A number, dragged, or slid across its hint's range; within `range` if given, its hint's otherwise, and
    /// always its type's.
    fn number(
        &self,
        ui: &mut Ui,
        path: &[ValueStep],
        number: Number,
        range: Option<RangeInclusive<f64>>,
        edits: &mut Vec<FieldEdit>,
    ) {
        let hint = self.hint(path);
        let (low, high) = number.bounds();
        let range = range
            .or_else(|| hint.and_then(|hint| hint.range.clone()))
            .map_or(low..=high, |range| {
                range.start().max(low)..=range.end().min(high)
            });
        let unit = hint
            .and_then(|hint| hint.unit.clone())
            .or_else(|| unit_of(path).map(str::to_owned));
        let suffix = unit.map(|unit| format!(" {unit}")).unwrap_or_default();
        let mut value = number.as_f64();
        let is_slider = hint.is_some_and(|hint| hint.is_slider)
            && range.start().is_finite()
            && range.end().is_finite();
        let response = if is_slider {
            let mut slider = Slider::new(&mut value, range).suffix(suffix);
            if number.is_integer() {
                slider = slider.integer();
            }
            ui.add(slider)
        } else {
            let decimals = if number.is_integer() { 0 } else { MAX_DECIMALS };
            ui.add(
                DragValue::new(&mut value)
                    .range(range)
                    .speed(
                        hint.and_then(|hint| hint.drag_speed)
                            .unwrap_or_else(|| drag_speed(number, unit_of(path))),
                    )
                    .max_decimals(decimals)
                    .suffix(suffix),
            )
        };
        if response.changed() {
            let is_gesture = response.dragged() || response.has_focus();
            edits.push(set(
                path,
                SceneValue::Number(number.with_f64(value)),
                is_gesture,
            ));
        }
    }

    /// A text, changed once typed (Enter, or the field left): a path typed letter by letter would load each
    /// unfinished one. An asset's path is also picked in the content.
    fn text(&self, ui: &mut Ui, path: &[ValueStep], text: &str, edits: &mut Vec<FieldEdit>) {
        let id = Id::unique(("editor.inspector.text", self.component, path));
        let buffer_id = id.with("typed");
        let mut typed: String = ui
            .data(|data| data.get_temp(buffer_id))
            .unwrap_or_else(|| text.to_owned());
        let response = ui.add(TextEdit::singleline(&mut typed).id(id));
        if response.has_focus() {
            ui.data_mut(|data| data.insert_temp(buffer_id, typed.clone()));
        } else {
            ui.data_mut(|data| data.remove::<String>(buffer_id));
        }
        if response.lost_focus() && typed != text {
            edits.push(set(path, SceneValue::String(typed), false));
        }
        let suffix = self
            .hint(path)
            .and_then(|hint| hint.asset_suffix.as_deref());
        if let (Some(suffix), Some(files)) = (suffix, self.files) {
            ui.menu_button("…", |ui| {
                let found = files_ending_with(files, suffix);
                if found.is_empty() {
                    ui.weak(format!("No `{suffix}` file in the content"));
                }
                for file in found {
                    if ui.button(file.as_str()).clicked() {
                        edits.push(set(
                            path,
                            SceneValue::String(file.as_str().to_owned()),
                            false,
                        ));
                    }
                }
            })
            .response
            .on_hover_text("Pick a file of the content");
        }
    }

    /// A color: a button opening a picker, then its channels, linear, at least 0.
    fn color(
        &self,
        ui: &mut Ui,
        path: &mut Vec<ValueStep>,
        value: &SceneValue,
        [red, green, blue]: [f32; 3],
        edits: &mut Vec<FieldEdit>,
    ) {
        let mut picked = Rgba::from_rgb(red, green, blue);
        if color_edit_button_rgba(ui, &mut picked, Alpha::Opaque).changed() {
            let mut new = value.clone();
            for (channel, amount) in COLOR_CHANNELS
                .iter()
                .zip([picked.r(), picked.g(), picked.b()])
            {
                if let Some(field) = new.at_mut(&[ValueStep::Field(channel)]) {
                    *field = SceneValue::Number(Number::F32(amount));
                }
            }
            edits.push(set(path, new, true));
        }
        for (channel, amount) in COLOR_CHANNELS.iter().zip([red, green, blue]) {
            path.push(ValueStep::Field(channel));
            self.number(
                ui,
                path,
                Number::F32(amount),
                Some(0.0..=f64::INFINITY),
                edits,
            );
            path.pop();
        }
    }
}

fn set(path: &[ValueStep], value: SceneValue, is_gesture: bool) -> FieldEdit {
    FieldEdit {
        path: path.to_vec(),
        op: ValueOp::Set(value),
        is_gesture,
    }
}

/// Whether `value` fits on a row: a single value, a color, a vector, an option of one.
fn is_inline(value: &SceneValue) -> bool {
    match value {
        SceneValue::Bool(_)
        | SceneValue::Number(_)
        | SceneValue::Char(_)
        | SceneValue::String(_)
        | SceneValue::Bytes(_)
        | SceneValue::Unit
        | SceneValue::Option(None) => true,
        SceneValue::Option(Some(inner)) => is_inline(inner),
        SceneValue::Struct {
            shape: Shape::Newtype(inner),
            ..
        } => is_inline(inner),
        SceneValue::Struct {
            shape: Shape::Unit, ..
        }
        | SceneValue::Variant {
            shape: Shape::Unit, ..
        } => true,
        _ => color_of(value).is_some() || vector_of(value).is_some(),
    }
}

/// The channels of `value` if it is a color: a struct of `red`, `green` and `blue` numbers.
fn color_of(value: &SceneValue) -> Option<[f32; 3]> {
    let fields = value.fields()?;
    if fields.len() != COLOR_CHANNELS.len() {
        return None;
    }
    let mut channels = [0.0; 3];
    for ((name, field), (expected, channel)) in
        fields.iter().zip(COLOR_CHANNELS.iter().zip(&mut channels))
    {
        let SceneValue::Number(number) = field else {
            return None;
        };
        if name != expected {
            return None;
        }
        // Colors are `f32`: the editor shows them so.
        #[allow(clippy::cast_possible_truncation, reason = "a color's channel")]
        {
            *channel = number.as_f64() as f32;
        }
    }
    Some(channels)
}

/// The values of `value` if it is a vector: a tuple of two to four numbers.
fn vector_of(value: &SceneValue) -> Option<&[SceneValue]> {
    let elements = match value {
        SceneValue::Tuple(elements)
        | SceneValue::Struct {
            shape: Shape::Tuple(elements),
            ..
        } => elements,
        _ => return None,
    };
    (VECTOR_LENGTHS.contains(&elements.len())
        && elements
            .iter()
            .all(|element| matches!(element, SceneValue::Number(_))))
    .then_some(elements.as_slice())
}

/// The unit of the nearest field holding the value at `path`, from the end of its name.
fn unit_of(path: &[ValueStep]) -> Option<&'static str> {
    let name = path.iter().rev().find_map(|step| match step {
        ValueStep::Field(name) => Some(*name),
        _ => None,
    })?;
    UNIT_SUFFIXES
        .iter()
        .find(|(suffix, _)| name.ends_with(suffix))
        .map(|(_, unit)| *unit)
}

/// A field's name as a label: its unit left to the value, words apart (`range_m`: "range").
fn label_of(name: &str) -> String {
    let bare = UNIT_SUFFIXES
        .iter()
        .find_map(|(suffix, _)| name.strip_suffix(suffix))
        .unwrap_or(name);
    bare.replace('_', " ")
}

/// How a map's key shows.
fn key_label(key: &SceneValue, index: usize) -> String {
    match key {
        SceneValue::String(text) => text.clone(),
        SceneValue::Number(number) => number.as_f64().to_string(),
        _ => index.to_string(),
    }
}

/// How fast `number`, of `unit`, changes as it is dragged, per point.
fn drag_speed(number: Number, unit: Option<&str>) -> f64 {
    if number.is_integer() {
        INTEGER_PER_POINT
    } else if unit == Some("°") {
        DEGREES_PER_POINT
    } else {
        number.as_f64().abs().max(1.0) * DRAG_SHARE_PER_POINT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn color(red: f32, green: f32, blue: f32) -> SceneValue {
        let channel = |amount| SceneValue::Number(Number::F32(amount));
        SceneValue::Struct {
            name: "Color",
            shape: Shape::Fields(vec![
                ("red", channel(red)),
                ("green", channel(green)),
                ("blue", channel(blue)),
            ]),
        }
    }

    #[test]
    fn colors_and_vectors_are_told_from_their_shape() {
        assert_eq!(color_of(&color(1.0, 0.5, 0.25)), Some([1.0, 0.5, 0.25]));
        let point = SceneValue::Struct {
            name: "Vec3",
            shape: Shape::Tuple(vec![SceneValue::Number(Number::F32(1.0)); 3]),
        };
        assert_eq!(vector_of(&point).map(<[_]>::len), Some(3));
        assert!(color_of(&point).is_none());
        let single = SceneValue::Tuple(vec![SceneValue::Number(Number::F32(1.0))]);
        assert!(vector_of(&single).is_none());
        let words = SceneValue::Tuple(vec![SceneValue::String(String::new()); 2]);
        assert!(vector_of(&words).is_none());
    }

    #[test]
    fn units_and_labels_come_from_field_names() {
        let size = [ValueStep::Field("size_m"), ValueStep::Element(1)];
        assert_eq!(unit_of(&size), Some("m"));
        assert_eq!(unit_of(&[ValueStep::Field("heading_deg")]), Some("°"));
        let temperature = [ValueStep::Field("temperature_k"), ValueStep::Inner];
        assert_eq!(unit_of(&temperature), Some("K"));
        assert_eq!(label_of("temperature_k"), "temperature");
        assert_eq!(unit_of(&[ValueStep::Field("animation")]), None);
        assert_eq!(label_of("intensity_lm"), "intensity");
        assert_eq!(label_of("casts_shadows"), "casts shadows");
    }

    #[test]
    fn a_change_applies_where_its_path_leads() {
        let mut tags = SceneValue::Seq(vec![SceneValue::String("torch".to_owned())]);
        ValueOp::Push(SceneValue::String("lit".to_owned())).apply(&mut tags, &[]);
        ValueOp::Remove(0).apply(&mut tags, &[]);
        ValueOp::Remove(7).apply(&mut tags, &[]);
        assert_eq!(
            tags,
            SceneValue::Seq(vec![SceneValue::String("lit".to_owned())])
        );

        let mut light = color(1.0, 1.0, 1.0);
        ValueOp::Set(SceneValue::Number(Number::F32(0.2)))
            .apply(&mut light, &[ValueStep::Field("green")]);
        assert_eq!(light, color(1.0, 0.2, 1.0));
    }

    #[test]
    fn angles_drag_by_degrees_and_integers_slowly() {
        assert!((drag_speed(Number::F32(0.0), Some("°")) - DEGREES_PER_POINT).abs() < f64::EPSILON);
        assert!((drag_speed(Number::U8(2), None) - INTEGER_PER_POINT).abs() < f64::EPSILON);
        assert!((drag_speed(Number::F32(800.0), Some("lm")) - 8.0).abs() < f64::EPSILON);
    }
}
