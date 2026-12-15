//! The hints of volumes and of what they carry (ADR 0080). A volume's shape is picked in a list, its sizes and its
//! margin never negative. Each field of a look (`PostProcess`), a fog (`Fog`) or an ambient light (`AmbientLight`) a
//! volume names starts, when its box is ticked, from the engine's default, which changes nothing until it is moved; the white balance takes Blender's
//! ranges, the shares their own as sliders.

use fresnel_assets::{SceneComponent, SceneValue, ValueStep};
use fresnel_render::{
    AmbientLight, BlendedAmbientLight, BlendedFog, Fog, FramePostProcess, PostProcess,
};
use fresnel_volumes::{SavedVolume, Volume, VolumeShape};

use super::InspectorHints;

/// A volume's fields that cannot be negative: its margin and its shape's sizes.
const VOLUME_SIZES: [&str; 4] = [
    "margin_m",
    "shape.size_m",
    "shape.radius_m",
    "shape.height_m",
];
/// The shares of a look, from none to whole, as sliders: the bloom's, the reflections', the vignette's up to its
/// strongest.
const SHARE: (f64, f64) = (0.0, 1.0);
/// How colorful a look makes the picture: from grey to twice as colorful as lit.
const SATURATION: (f64, f64) = (0.0, 2.0);
/// A lift's base value: Blender's slider takes it from −1 to 1 around none.
const LIFT_BASE: (f64, f64) = (-1.0, 1.0);
/// The film grain's strength: a few hundredths of the encoded brightness at most.
const FILM_GRAIN: (f64, f64) = (0.0, 0.1);
/// How fast a temperature changes as it is dragged, in kelvins per point: across Blender's range in a long drag.
const KELVINS_PER_POINT: f64 = 10.0;
/// The least a fog's falloff takes, in meters: above 0, a mist a centimeter thick.
const LEAST_FALLOFF_M: f64 = 0.01;
/// The least size a fog's swirls take, in meters: above 0, and swirls smaller than a few cells of the volumetric fog
/// would shimmer as the camera moves.
const LEAST_SWIRL_SIZE_M: f64 = 0.25;
/// How much a fog's density varies, as a slider: from even to clear patches.
const DENSITY_VARIATION: (f64, f64) = (0.0, 1.0);

/// Adds the hints of volumes, looks, fogs and ambient lights to `hints`.
pub(super) fn add(hints: &mut InspectorHints) {
    for field in VOLUME_SIZES {
        hints.field(Volume::NAME, field).range(0.0, f64::INFINITY);
    }
    hints.field(Volume::NAME, "shape").choices(shapes());
    let defaults = [
        (
            PostProcess::NAME,
            SceneValue::of(&PostProcess::from(FramePostProcess::DEFAULT)),
        ),
        (Fog::NAME, SceneValue::of(&Fog::from(BlendedFog::DEFAULT))),
        (
            AmbientLight::NAME,
            SceneValue::of(&AmbientLight::from(BlendedAmbientLight::default())),
        ),
    ];
    for (component, named) in defaults {
        if let Ok(named) = named {
            starts_at_defaults(hints, component, &named);
        }
    }
    let (coldest, warmest) = PostProcess::TEMPERATURE_RANGE_K;
    hints
        .field(PostProcess::NAME, "temperature_k")
        .range(f64::from(coldest), f64::from(warmest))
        .drag_speed(KELVINS_PER_POINT);
    let (least_tint, most_tint) = PostProcess::TINT_RANGE;
    let sliders = [
        ("tint", (f64::from(least_tint), f64::from(most_tint))),
        ("bloom_intensity", SHARE),
        ("reflection_intensity", SHARE),
        (
            "reflection_max_roughness",
            (0.0, f64::from(PostProcess::MAX_REFLECTION_ROUGHNESS)),
        ),
        ("saturation", SATURATION),
        ("lift_base", LIFT_BASE),
        ("vignette", (0.0, f64::from(PostProcess::MAX_VIGNETTE))),
        ("film_grain", FILM_GRAIN),
    ];
    for (field, (min, max)) in sliders {
        hints
            .field(PostProcess::NAME, field)
            .range(min, max)
            .slider();
    }
    for field in ["gamma_base", "gain_base"] {
        hints
            .field(PostProcess::NAME, field)
            .range(0.0, f64::INFINITY);
    }
    for field in ["density", "height_variation_m"] {
        hints.field(Fog::NAME, field).range(0.0, f64::INFINITY);
    }
    hints
        .field(Fog::NAME, "falloff_m")
        .range(LEAST_FALLOFF_M, f64::INFINITY);
    hints
        .field(Fog::NAME, "swirl_size_m")
        .range(LEAST_SWIRL_SIZE_M, f64::INFINITY);
    let (least_variation, most_variation) = DENSITY_VARIATION;
    hints
        .field(Fog::NAME, "density_variation")
        .range(least_variation, most_variation)
        .slider();
}

/// Every shape a volume takes, at its default size, as its saved form writes it.
fn shapes() -> Vec<SceneValue> {
    VolumeShape::NAMES
        .iter()
        .filter_map(|&name| {
            let volume = Volume::new(VolumeShape::named(name)?);
            let saved = SceneValue::of(&SavedVolume::from(&volume)).ok()?;
            saved.at(&[ValueStep::Field("shape")]).cloned()
        })
        .collect()
}

/// Gives each optional field of `component` the value it holds in `named`, a saved form of it naming every field,
/// to start from.
fn starts_at_defaults(hints: &mut InspectorHints, component: &str, named: &SceneValue) {
    for (field, value) in named.fields().unwrap_or_default() {
        if let SceneValue::Option(Some(inner)) = value {
            hints.field(component, field).starts_at((**inner).clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use fresnel_assets::Number;

    use super::*;

    #[test]
    fn a_volume_picks_its_shape_and_its_look_starts_from_the_engine_s() {
        let hints = InspectorHints::default();
        let shape = hints.get(Volume::NAME, "shape").expect("hinted");
        let names: Vec<_> = shape
            .choices
            .iter()
            .filter_map(|choice| match choice {
                SceneValue::Variant { variant, .. } => Some(*variant),
                _ => None,
            })
            .collect();
        assert_eq!(names, VolumeShape::NAMES);
        let start = |component, field| {
            hints
                .get(component, field)
                .and_then(|hint| hint.starts_at.clone())
        };
        assert_eq!(
            start(PostProcess::NAME, "saturation"),
            Some(SceneValue::Number(Number::F32(1.0)))
        );
        assert_eq!(
            start(PostProcess::NAME, "temperature_k"),
            Some(SceneValue::Number(Number::F32(6500.0)))
        );
        assert_eq!(
            start(Fog::NAME, "falloff_m"),
            Some(SceneValue::Number(Number::F32(1.0)))
        );
        assert!(start(PostProcess::NAME, "gain_color").is_some(), "white");
        assert_eq!(
            start(PostProcess::NAME, "reflection_max_roughness"),
            Some(SceneValue::Number(Number::F32(0.6)))
        );
        assert_eq!(
            start(AmbientLight::NAME, "illuminance_lux"),
            Some(SceneValue::Number(Number::F32(
                BlendedAmbientLight::default().illuminance_lux
            )))
        );
        assert!(start(AmbientLight::NAME, "sky").is_some(), "white");
    }
}
