//! Decals in scene files: their image by its path, angles in degrees, durations in seconds as `_s` (the editor's
//! unit), fields at their default left out.

use fresnel_assets::{
    SaveProblem, SceneComponent, SceneLoadContext, SceneSaveContext, VirtualPath, saved_degrees,
};
use serde::{Deserialize, Serialize};

use crate::decal::{Decal, DecalLayers};
use crate::light::STRAIGHT_DOWN;

/// A [`Decal`] as scene files write it: `Decal: (sprite: "sprites/scorch/sprite.ron")`, with `aim_heading_deg` and
/// `aim_elevation_deg`, in degrees, `scale`, `depth_m`, `opacity`, `layers`, `emission_nits`, `fade_in_s`,
/// `lifetime_s` and `fade_out_s` when they are not [`Decal::new`]'s.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedDecal {
    sprite: VirtualPath,
    #[serde(default)]
    aim_heading_deg: f32,
    #[serde(default = "straight_down_deg")]
    aim_elevation_deg: f32,
    #[serde(default = "one")]
    scale: f32,
    #[serde(default = "default_depth_m")]
    depth_m: f32,
    #[serde(default = "one")]
    opacity: f32,
    #[serde(default)]
    layers: DecalLayers,
    #[serde(default)]
    emission_nits: f32,
    #[serde(default)]
    fade_in_s: f32,
    #[serde(default)]
    lifetime_s: Option<f32>,
    #[serde(default)]
    fade_out_s: f32,
}

impl SceneComponent for Decal {
    const NAME: &'static str = "Decal";
    type Saved = SavedDecal;

    fn from_saved(saved: SavedDecal, context: &mut SceneLoadContext<'_>) -> Self {
        Self {
            scale: saved.scale,
            depth_m: saved.depth_m,
            opacity: saved.opacity,
            layers: saved.layers,
            emission_nits: saved.emission_nits,
            fade_in_secs: saved.fade_in_s,
            lifetime_secs: saved.lifetime_s,
            fade_out_secs: saved.fade_out_s,
            ..Self::new(context.load(&saved.sprite)).aimed(
                saved.aim_heading_deg.to_radians(),
                saved.aim_elevation_deg.to_radians(),
            )
        }
    }

    fn to_saved(&self, context: &SceneSaveContext<'_>) -> Result<SavedDecal, SaveProblem> {
        Ok(SavedDecal {
            sprite: context.path(self.sprite)?,
            aim_heading_deg: saved_degrees(self.aim_heading),
            aim_elevation_deg: saved_degrees(self.aim_elevation),
            scale: self.scale,
            depth_m: self.depth_m,
            opacity: self.opacity,
            layers: self.layers,
            emission_nits: self.emission_nits,
            fade_in_s: self.fade_in_secs,
            lifetime_s: self.lifetime_secs,
            fade_out_s: self.fade_out_secs,
        })
    }
}

/// A decal's default elevation, straight down, in degrees.
fn straight_down_deg() -> f32 {
    STRAIGHT_DOWN.to_degrees()
}

fn one() -> f32 {
    1.0
}

fn default_depth_m() -> f32 {
    Decal::DEFAULT_DEPTH_M
}
