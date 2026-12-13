//! The lights the menus make (New light): a new entity holding a light already lit, over the scene view's center,
//! to tune with the inspector and the gizmos. A component added blank in the inspector would give no light, reach
//! nowhere and, for a spot, shine through a closed cone.

use fresnel_assets::{BlankForm, SceneComponent, SceneRegistry, SceneValue, ValueStep};
use fresnel_render::{AreaLight, PointLight, SpotLight};

use crate::saved_values::set_number_at;

/// How high above the grid's plane a new light stands, in meters: a lamp's height over a hole.
pub(crate) const HEIGHT_M: f32 = 2.0;
/// A new point or spot light's bulb, in lumens: a 60 W bulb's.
const BULB_LM: f64 = 800.0;
/// A new point light's range, in meters: a torch's.
const POINT_RANGE_M: f64 = 3.0;
/// A new spot light's range, in meters: from its height, well past the ground its cone lights.
const SPOT_RANGE_M: f64 = 8.0;
/// A new area light's light, in lumens, its range and its sides, in meters: a ceiling panel's (ADR 0079).
const AREA_LM: f64 = 2_000.0;
const AREA_RANGE_M: f64 = 6.0;
const AREA_WIDTH_M: f64 = 1.0;
const AREA_HEIGHT_M: f64 = 0.5;

/// A kind of light the menus make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NewLight {
    Point,
    Spot,
    Area,
}

impl NewLight {
    /// Every kind, in the menus' order.
    pub(crate) const ALL: [Self; 3] = [Self::Point, Self::Spot, Self::Area];

    /// Its entry in the menus.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Point => "Point light",
            Self::Spot => "Spot light",
            Self::Area => "Area light",
        }
    }

    /// Its component's name in scene files.
    fn component(self) -> &'static str {
        match self {
            Self::Point => PointLight::NAME,
            Self::Spot => SpotLight::NAME,
            Self::Area => AreaLight::NAME,
        }
    }

    /// The fields of its saved form a new light sets, and their values: white, lit, reaching the ground, a spot's
    /// cone Blender's, both spot and area lights shining straight down.
    fn fields(self) -> Vec<(&'static str, f64)> {
        let straight_down = f64::from(SpotLight::STRAIGHT_DOWN.to_degrees());
        match self {
            Self::Point => vec![("intensity_lm", BULB_LM), ("range_m", POINT_RANGE_M)],
            Self::Spot => vec![
                ("intensity_lm", BULB_LM),
                ("range_m", SPOT_RANGE_M),
                (
                    "cone_angle_deg",
                    f64::from(SpotLight::DEFAULT_CONE_ANGLE.to_degrees()),
                ),
                ("cone_blend", f64::from(SpotLight::DEFAULT_CONE_BLEND)),
                ("aim_elevation_deg", straight_down),
            ],
            Self::Area => vec![
                ("intensity_lm", AREA_LM),
                ("range_m", AREA_RANGE_M),
                ("width_m", AREA_WIDTH_M),
                ("height_m", AREA_HEIGHT_M),
                ("aim_elevation_deg", straight_down),
            ],
        }
    }

    /// The light's component, by name, with its saved form, as `registry` makes it.
    ///
    /// # Errors
    ///
    /// Why it cannot be made: the game registered no such light, or its form refuses a blank value.
    pub(crate) fn component_value(
        self,
        registry: &SceneRegistry,
    ) -> Result<(&'static str, SceneValue), String> {
        let name = self.component();
        let mut value = registry
            .blank(name, BlankForm::Empty)
            .ok_or_else(|| format!("the game registered no `{name}`"))??;
        for (field, number) in self.fields() {
            set_number_at(&mut value, &[ValueStep::Field(field)], number);
        }
        Ok((name, value))
    }
}

#[cfg(test)]
mod tests {
    use crate::saved_values::number_at;

    use super::*;

    #[test]
    fn a_new_light_is_lit_and_a_spot_shines_down_in_blender_s_cone() {
        let mut registry = SceneRegistry::new();
        registry
            .register::<PointLight>()
            .register::<SpotLight>()
            .register::<AreaLight>();
        for light in NewLight::ALL {
            let (name, value) = light.component_value(&registry).expect("registered");
            assert_eq!(name, light.component());
            let field = |field| number_at(&value, &[ValueStep::Field(field)]);
            assert!(
                field("intensity_lm").is_some_and(|lumens| lumens > 0.0),
                "{light:?}"
            );
        }
        let (_, spot) = NewLight::Spot
            .component_value(&registry)
            .expect("registered");
        let field = |field| number_at(&spot, &[ValueStep::Field(field)]);
        let cone = field("cone_angle_deg").expect("a cone");
        assert!((cone - 45.0).abs() < 1e-4, "{cone}");
        let elevation = field("aim_elevation_deg").expect("an aim");
        assert!((elevation + 90.0).abs() < 1e-4, "{elevation}");
        assert!(
            NewLight::Area
                .component_value(&SceneRegistry::new())
                .is_err()
        );
    }
}
