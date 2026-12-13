//! The lights in scene files: units in their names, angles in degrees, white left out.

use fresnel_assets::{
    SaveProblem, SceneComponent, SceneLoadContext, SceneSaveContext, saved_degrees,
};
use serde::{Deserialize, Serialize};

use super::white;
use crate::color::Color;
use crate::light::{AmbientLight, AreaLight, DirectionalLight, PointLight, SpotLight};

/// A [`PointLight`] as scene files write it: `PointLight: (intensity_lm: 800.0, range_m: 8.0)`, with `color` when
/// it is not white and `casts_shadows: true` when it casts shadows.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedPointLight {
    #[serde(default = "white")]
    color: Color,
    intensity_lm: f32,
    range_m: f32,
    #[serde(default)]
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

/// A [`SpotLight`] as scene files write it: `SpotLight: (intensity_lm: 800.0, range_m: 8.0, cone_angle_deg: 45.0,
/// cone_blend: 0.15, aim_heading_deg: 0.0, aim_elevation_deg: -90.0)`, with `color` when it is not white and
/// `casts_shadows: true` when it casts shadows.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedSpotLight {
    #[serde(default = "white")]
    color: Color,
    intensity_lm: f32,
    range_m: f32,
    cone_angle_deg: f32,
    cone_blend: f32,
    aim_heading_deg: f32,
    aim_elevation_deg: f32,
    #[serde(default)]
    casts_shadows: bool,
}

impl SceneComponent for SpotLight {
    const NAME: &'static str = "SpotLight";
    type Saved = SavedSpotLight;

    fn from_saved(saved: SavedSpotLight, _context: &mut SceneLoadContext<'_>) -> Self {
        Self {
            casts_shadows: saved.casts_shadows,
            ..Self::new(saved.color, saved.intensity_lm, saved.range_m)
                .with_cone(saved.cone_angle_deg.to_radians(), saved.cone_blend)
                .aimed(
                    saved.aim_heading_deg.to_radians(),
                    saved.aim_elevation_deg.to_radians(),
                )
        }
    }

    fn to_saved(&self, _context: &SceneSaveContext<'_>) -> Result<SavedSpotLight, SaveProblem> {
        Ok(SavedSpotLight {
            color: self.color,
            intensity_lm: self.intensity_lm,
            range_m: self.range_m,
            cone_angle_deg: saved_degrees(self.cone_angle),
            cone_blend: self.cone_blend,
            aim_heading_deg: saved_degrees(self.aim_heading),
            aim_elevation_deg: saved_degrees(self.aim_elevation),
            casts_shadows: self.casts_shadows,
        })
    }
}

/// An [`AreaLight`] as scene files write it: `AreaLight: (intensity_lm: 2000.0, range_m: 6.0, width_m: 1.0,
/// height_m: 0.5, aim_heading_deg: 90.0, aim_elevation_deg: 0.0)`, with `color` when it is not white and
/// `casts_shadows: true` when it casts shadows.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedAreaLight {
    #[serde(default = "white")]
    color: Color,
    intensity_lm: f32,
    range_m: f32,
    width_m: f32,
    height_m: f32,
    aim_heading_deg: f32,
    aim_elevation_deg: f32,
    #[serde(default)]
    casts_shadows: bool,
}

impl SceneComponent for AreaLight {
    const NAME: &'static str = "AreaLight";
    type Saved = SavedAreaLight;

    fn from_saved(saved: SavedAreaLight, _context: &mut SceneLoadContext<'_>) -> Self {
        Self {
            casts_shadows: saved.casts_shadows,
            ..Self::new(
                saved.color,
                saved.intensity_lm,
                saved.range_m,
                saved.width_m,
                saved.height_m,
            )
            .aimed(
                saved.aim_heading_deg.to_radians(),
                saved.aim_elevation_deg.to_radians(),
            )
        }
    }

    fn to_saved(&self, _context: &SceneSaveContext<'_>) -> Result<SavedAreaLight, SaveProblem> {
        Ok(SavedAreaLight {
            color: self.color,
            intensity_lm: self.intensity_lm,
            range_m: self.range_m,
            width_m: self.width_m,
            height_m: self.height_m,
            aim_heading_deg: saved_degrees(self.aim_heading),
            aim_elevation_deg: saved_degrees(self.aim_elevation),
            casts_shadows: self.casts_shadows,
        })
    }
}

/// A [`DirectionalLight`] as scene files write it: `DirectionalLight: (illuminance_lux: 400.0, heading_deg: 135.0,
/// elevation_deg: 20.0)`, with `color` when it is not white.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedDirectionalLight {
    #[serde(default = "white")]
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
