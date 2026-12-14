//! Hints for the inspector, where the widget it picks from a field's value is not enough: a range, a slider, an
//! asset picked in the content, the value an option starts from when set, the values a field chooses among. The
//! engine gives its own components' hints (its volumes' and what they carry in `volumes`); a game's editor binary
//! adds its own.

mod volumes;

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use fresnel_assets::SceneValue;

/// The inspector's hints, by component and field: what [`EditorSettings::hints`](crate::EditorSettings::hints)
/// holds. The default holds the engine's components' hints.
///
/// The inspector shows any registered component without hints: a number as a value dragged, `(red, green, blue)`
/// as a color, a tuple of numbers as a vector, a list with its elements, the unit from the field's name
/// (`range_m`: meters, `heading_deg`: degrees). A hint refines a field:
///
/// ```
/// let mut hints = fresnel_editor::InspectorHints::default();
/// hints.field("Health", "points").range(0.0, 100.0).slider();
/// hints.field("Door", "key_script").asset(".luau");
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct InspectorHints {
    /// By component name, then field path.
    by_field: BTreeMap<(String, String), FieldHint>,
}

/// How the inspector shows one field.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FieldHint {
    pub(crate) range: Option<RangeInclusive<f64>>,
    pub(crate) is_slider: bool,
    pub(crate) asset_suffix: Option<String>,
    pub(crate) unit: Option<String>,
    pub(crate) drag_speed: Option<f64>,
    pub(crate) starts_at: Option<SceneValue>,
    pub(crate) choices: Vec<SceneValue>,
}

/// Fields whose values cannot be negative: intensities, sizes, distances.
const NOT_NEGATIVE: [(&str, &str); 19] = [
    ("Sprite", "size"),
    ("Sprite", "emission_nits"),
    ("AnimatedSprite", "emission_nits"),
    ("PointLight", "intensity_lm"),
    ("PointLight", "range_m"),
    ("SpotLight", "intensity_lm"),
    ("SpotLight", "range_m"),
    ("AreaLight", "intensity_lm"),
    ("AreaLight", "range_m"),
    ("AreaLight", "width_m"),
    ("AreaLight", "height_m"),
    ("DirectionalLight", "illuminance_lux"),
    ("AmbientLight", "illuminance_lux"),
    ("Trigger", "size_m"),
    ("Decal", "scale"),
    ("Decal", "depth_m"),
    ("Decal", "emission_nits"),
    ("Decal", "fade_in_s"),
    ("Decal", "fade_out_s"),
];
/// Fields naming an asset, and how its file's name ends.
const ASSETS: [(&str, &str, &str); 6] = [
    ("Sprite", "texture", ".png"),
    ("AnimatedSprite", "sprite", "sprite.ron"),
    ("Decal", "sprite", "sprite.ron"),
    ("StaticCollider", "", ".fcol"),
    ("Script", "", ".luau"),
    ("PresentationScript", "", ".luau"),
];
/// How fast intensities change as they are dragged, per point: from an unlit torch to a bright one in a short drag.
const LUMENS_PER_POINT: f64 = 5.0;
/// How fast glows' brightness changes as it is dragged, per point.
const NITS_PER_POINT: f64 = 1.0;
/// Quarter turns a [`Turn`](fresnel_app::Turn) holds.
const QUARTER_TURNS: RangeInclusive<f64> = 0.0..=3.0;
/// How high the sun stands, in degrees: from the horizon to the zenith.
const ELEVATION_DEG: RangeInclusive<f64> = 0.0..=90.0;
/// Which way a spot light shines, or an area light's lit side faces, in degrees from the horizon: from straight down
/// to straight up.
const AIM_ELEVATION_DEG: RangeInclusive<f64> = -90.0..=90.0;
/// A spot light's cone, its full angle in degrees: up to a half-space.
const CONE_ANGLE_DEG: RangeInclusive<f64> = 0.0..=180.0;
/// How soft a spot light's edge is: from hard to fading from the axis.
const CONE_BLEND: RangeInclusive<f64> = 0.0..=1.0;

impl Default for InspectorHints {
    /// The engine's components' hints.
    fn default() -> Self {
        let mut hints = Self::none();
        for (component, field) in NOT_NEGATIVE {
            hints.field(component, field).range(0.0, f64::INFINITY);
        }
        for (component, field, suffix) in ASSETS {
            hints.field(component, field).asset(suffix);
        }
        for component in ["PointLight", "SpotLight", "AreaLight"] {
            hints
                .field(component, "intensity_lm")
                .drag_speed(LUMENS_PER_POINT);
        }
        for (field, range) in [
            ("cone_angle_deg", CONE_ANGLE_DEG),
            ("cone_blend", CONE_BLEND),
        ] {
            hints
                .field("SpotLight", field)
                .range(*range.start(), *range.end())
                .slider();
        }
        for component in ["SpotLight", "AreaLight", "Decal"] {
            hints
                .field(component, "aim_elevation_deg")
                .range(*AIM_ELEVATION_DEG.start(), *AIM_ELEVATION_DEG.end());
        }
        for component in ["Sprite", "AnimatedSprite", "Decal"] {
            hints
                .field(component, "emission_nits")
                .drag_speed(NITS_PER_POINT);
        }
        // How much of a decal shows, and of each of its layers: from none to all.
        for field in ["opacity", "layers.albedo", "layers.normal", "layers.orm"] {
            hints.field("Decal", field).range(0.0, 1.0).slider();
        }
        // A sprite's size is in meters, which its name does not say.
        hints.field("Sprite", "size").unit("m");
        for corner in ["region.min", "region.max"] {
            hints.field("Sprite", corner).range(0.0, 1.0);
        }
        hints
            .field("Turn", "")
            .range(*QUARTER_TURNS.start(), *QUARTER_TURNS.end())
            .slider();
        hints
            .field("DirectionalLight", "elevation_deg")
            .range(*ELEVATION_DEG.start(), *ELEVATION_DEG.end());
        volumes::add(&mut hints);
        hints
    }
}

impl InspectorHints {
    /// No hint at all, not even the engine's.
    #[must_use]
    pub fn none() -> Self {
        Self {
            by_field: BTreeMap::new(),
        }
    }

    /// The hint of the field at `path` of the component named `component` in scene files, to refine: `path` names
    /// the fields from the component's value down, separated by `.` (`"region.min"`); empty for the component's
    /// value itself (`Turn: 1`).
    pub fn field(&mut self, component: &str, path: &str) -> &mut FieldHint {
        self.by_field
            .entry((component.to_owned(), path.to_owned()))
            .or_default()
    }

    /// The hint of the field at `path` of `component`, if any.
    pub(crate) fn get(&self, component: &str, path: &str) -> Option<&FieldHint> {
        self.by_field.get(&(component.to_owned(), path.to_owned()))
    }
}

impl FieldHint {
    /// Values from `min` to `max`, both included; infinite for no bound. A vector's values each.
    pub fn range(&mut self, min: f64, max: f64) -> &mut Self {
        self.range = Some(min..=max);
        self
    }

    /// A slider across the range, rather than a value dragged.
    pub fn slider(&mut self) -> &mut Self {
        self.is_slider = true;
        self
    }

    /// The virtual path of an asset, picked among the content's files whose name ends with `suffix` (`".png"`).
    pub fn asset(&mut self, suffix: impl Into<String>) -> &mut Self {
        self.asset_suffix = Some(suffix.into());
        self
    }

    /// How much the value changes per point the pointer drags it: by default, a hundredth of its size (or of 1).
    pub fn drag_speed(&mut self, per_point: f64) -> &mut Self {
        self.drag_speed = Some(per_point);
        self
    }

    /// The unit shown after the value, for a field whose name does not tell it.
    pub fn unit(&mut self, unit: impl Into<String>) -> &mut Self {
        self.unit = Some(unit.into());
        self
    }

    /// The value an option starts from when its box is ticked, in place of a blank one (zeros): a value changing
    /// nothing, so that naming a field changes nothing until it is moved.
    pub fn starts_at(&mut self, value: SceneValue) -> &mut Self {
        self.starts_at = Some(value);
        self
    }

    /// The values the field chooses among, enum variants each shown by its name: picking one sets the field to it.
    pub fn choices(&mut self, values: Vec<SceneValue>) -> &mut Self {
        self.choices = values;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engine_hints_its_own_components_and_games_add_theirs() {
        let mut hints = InspectorHints::default();
        assert_eq!(
            hints
                .get("Script", "")
                .and_then(|hint| hint.asset_suffix.as_deref()),
            Some(".luau")
        );
        assert!(hints.get("Turn", "").is_some_and(|hint| hint.is_slider));
        assert!(
            hints
                .get("SpotLight", "cone_blend")
                .is_some_and(|hint| hint.is_slider && hint.range == Some(0.0..=1.0))
        );
        assert!(
            hints
                .get("AreaLight", "aim_elevation_deg")
                .is_some_and(|hint| hint.range == Some(-90.0..=90.0))
        );
        hints.field("Health", "points").range(0.0, 100.0).unit("HP");
        let health = hints.get("Health", "points").expect("added");
        assert_eq!(health.range, Some(0.0..=100.0));
        assert_eq!(health.unit.as_deref(), Some("HP"));
        assert!(InspectorHints::none().get("Script", "").is_none());
    }
}
