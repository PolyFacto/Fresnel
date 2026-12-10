//! The lights in scene files: units in their names, angles in degrees, white left out.

use fresnel_assets::{SaveProblem, SceneComponent, SceneLoadContext, SceneSaveContext};
use serde::{Deserialize, Serialize};

use super::{is_white, saved_degrees, white};
use crate::color::Color;
use crate::light::{AmbientLight, DirectionalLight, PointLight};

/// A [`PointLight`] as scene files write it: `PointLight: (intensity_lm: 800.0, range_m: 8.0)`, with `color` when
/// it is not white and `casts_shadows: true` when it casts shadows.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedPointLight {
    #[serde(default = "white", skip_serializing_if = "is_white")]
    color: Color,
    intensity_lm: f32,
    range_m: f32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    casts_shadows: bool,
}

impl SceneComponent for PointLight {
    const NAME: &'static str = "PointLight";
    type Saved = SavedPointLight;

    fn from_saved(saved: SavedPointLight, _context: &mut SceneLoadContext<'_>) -> Self {
        Self {
            casts_shadows: saved.casts_shadows,
            ..Self::new(saved.color, saved.intensity_lm, saved.range_m)
        }
    }

    fn to_saved(&self, _context: &SceneSaveContext<'_>) -> Result<SavedPointLight, SaveProblem> {
        Ok(SavedPointLight {
            color: self.color,
            intensity_lm: self.intensity_lm,
            range_m: self.range_m,
            casts_shadows: self.casts_shadows,
        })
    }
}

/// A [`DirectionalLight`] as scene files write it: `DirectionalLight: (illuminance_lux: 400.0, heading_deg: 135.0,
/// elevation_deg: 20.0)`, with `color` when it is not white.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedDirectionalLight {
    #[serde(default = "white", skip_serializing_if = "is_white")]
    color: Color,
    illuminance_lux: f32,
    heading_deg: f32,
    elevation_deg: f32,
}

impl SceneComponent for DirectionalLight {
    const NAME: &'static str = "DirectionalLight";
    type Saved = SavedDirectionalLight;

    fn from_saved(saved: SavedDirectionalLight, _context: &mut SceneLoadContext<'_>) -> Self {
        Self {
            color: saved.color,
            illuminance_lux: saved.illuminance_lux,
            heading: saved.heading_deg.to_radians(),
            elevation: saved.elevation_deg.to_radians(),
        }
    }

    fn to_saved(
        &self,
        _context: &SceneSaveContext<'_>,
    ) -> Result<SavedDirectionalLight, SaveProblem> {
        Ok(SavedDirectionalLight {
            color: self.color,
            illuminance_lux: self.illuminance_lux,
            heading_deg: saved_degrees(self.heading),
            elevation_deg: saved_degrees(self.elevation),
        })
    }
}

/// An [`AmbientLight`] as scene files write it: `AmbientLight: (sky: (red: 0.3, green: 0.4, blue: 0.6), ground:
/// (red: 0.2, green: 0.15, blue: 0.1), illuminance_lux: 2.0)`.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedAmbientLight {
    sky: Color,
    ground: Color,
    illuminance_lux: f32,
}

impl SceneComponent for AmbientLight {
    const NAME: &'static str = "AmbientLight";
    type Saved = SavedAmbientLight;

    fn from_saved(saved: SavedAmbientLight, _context: &mut SceneLoadContext<'_>) -> Self {
        Self {
            sky: saved.sky,
            ground: saved.ground,
            illuminance_lux: saved.illuminance_lux,
        }
    }

    fn to_saved(&self, _context: &SceneSaveContext<'_>) -> Result<SavedAmbientLight, SaveProblem> {
        Ok(SavedAmbientLight {
            sky: self.sky,
            ground: self.ground,
            illuminance_lux: self.illuminance_lux,
        })
    }
}
