//! The player's graphics settings: what the frame may cost, from four presets, each effect adjustable on its own
//! (ADR 0051).

use std::fmt;

use fresnel_ecs::Resource;
use serde::{Deserialize, Serialize};

use crate::anti_aliasing::AntiAliasing;
use crate::bloom::BloomResolution;
use crate::light_culling::LightCulling;
use crate::reflections::{ReflectionQuality, ReflectionResolution};
use crate::shadows::{MAX_SHADOWED_LIGHTS, ShadowQuality, ShadowResolution};
use crate::volumetric_fog::VolumetricFogQuality;

/// One of the four quality tiers of ADR 0011, from the minimum PC and the Steam Deck (`Low`) to where the full
/// visual ambition lives (`Ultra`): a starting point for [`RenderQuality`], which the player may then adjust effect
/// by effect.
///
/// ```
/// use fresnel_ecs::World;
/// use fresnel_render::{QualityPreset, RenderQuality};
///
/// let mut world = World::new();
/// // The player chose Low in the game's settings menu.
/// world.insert_resource(QualityPreset::Low.quality());
/// assert_eq!(QualityPreset::Low.quality().preset(), Some(QualityPreset::Low));
/// # let _ = RenderQuality::default();
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum QualityPreset {
    /// The minimum PC (GTX 1050 Ti class) and the Steam Deck, at 60 frames per second: the cheapest edge smoothing,
    /// the bloom from a quarter of the screen, a thousand lights, two of them casting shadows, decals without their
    /// relief, the mist lit by the ambient light alone, no reflections but the ambient light's.
    Low,
    /// Sharper edges (SMAA), the bloom's tightest glow, two thousand lights, three casting shadows, the light seen in
    /// the mist through a coarse grid, reflections from a ray for four pixels.
    Medium,
    /// The default: the temporal anti-aliasing, which steadies the detail inside sprites, four thousand lights,
    /// four casting shadows, the light seen in the mist through a fine grid.
    High,
    /// Everything at its finest: twice High's lights, shadows and reflections found at the screen's resolution, and
    /// the costliest options of the effects to come.
    Ultra,
}

impl QualityPreset {
    /// Every preset, from the cheapest to the finest.
    pub const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Ultra];
    /// The preset the renderer uses when the world has no [`RenderQuality`].
    pub const DEFAULT: Self = Self::High;

    /// What the preset sets each effect to. Choices and costs: `docs/architecture/rendering.md#quality-presets`.
    #[must_use]
    pub const fn quality(self) -> RenderQuality {
        let (anti_aliasing, bloom, max_lights, max_lights_per_tile) = match self {
            Self::Low => (AntiAliasing::Fxaa, BloomResolution::Quarter, 1_024, 64),
            Self::Medium => (AntiAliasing::Smaa, BloomResolution::Half, 2_048, 128),
            Self::High => (
                AntiAliasing::Taa,
                BloomResolution::Half,
                LightCulling::DEFAULT_MAX_LIGHTS,
                LightCulling::DEFAULT_MAX_LIGHTS_PER_TILE,
            ),
            Self::Ultra => (AntiAliasing::Taa, BloomResolution::Half, 8_192, 512),
        };
        let (shadow_resolution, shadow_steps, shadowed_lights) = match self {
            Self::Low => (ShadowResolution::Half, 8, 2),
            Self::Medium => (ShadowResolution::Half, 12, 3),
            Self::High => (
                ShadowResolution::Half,
                ShadowQuality::DEFAULT_STEPS,
                MAX_SHADOWED_LIGHTS,
            ),
            Self::Ultra => (ShadowResolution::Full, 24, MAX_SHADOWED_LIGHTS),
        };
        let (sun_map_px, point_map_px) = match self {
            Self::Low => (1_024, 256),
            Self::Medium => (2_048, 256),
            Self::High => (
                ShadowQuality::DEFAULT_SUN_MAP_PX,
                ShadowQuality::DEFAULT_POINT_MAP_PX,
            ),
            Self::Ultra => (4_096, ShadowQuality::DEFAULT_POINT_MAP_PX),
        };
        let volumetric_fog = match self {
            Self::Low => None,
            Self::Medium => Some(VolumetricFogQuality {
                columns: 80,
                rows: 45,
                slices: 32,
            }),
            Self::High | Self::Ultra => Some(VolumetricFogQuality {
                columns: VolumetricFogQuality::DEFAULT_COLUMNS,
                rows: VolumetricFogQuality::DEFAULT_ROWS,
                slices: VolumetricFogQuality::DEFAULT_SLICES,
            }),
        };
        let reflections = match self {
            Self::Low => None,
            Self::Medium => Some(ReflectionQuality {
                resolution: ReflectionResolution::Half,
                steps: 16,
            }),
            Self::High => Some(ReflectionQuality {
                resolution: ReflectionResolution::Half,
                steps: ReflectionQuality::DEFAULT_STEPS,
            }),
            Self::Ultra => Some(ReflectionQuality {
                resolution: ReflectionResolution::Full,
                steps: ReflectionQuality::DEFAULT_STEPS,
            }),
        };
        RenderQuality {
            reflections,
            decal_relief: !matches!(self, Self::Low),
            volumetric_fog,
            anti_aliasing,
            bloom: Some(bloom),
            light_culling: LightCulling {
                max_lights,
                max_lights_per_tile,
                is_enabled: true,
            },
            shadows: Some(ShadowQuality {
                resolution: shadow_resolution,
                steps: shadow_steps,
                max_lights: shadowed_lights,
                sun_map_px,
                point_map_px,
            }),
        }
    }
}

impl fmt::Display for QualityPreset {
    /// As a settings menu, the profiling overlay and the logs show it.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::Ultra => "Ultra",
        })
    }
}

/// The player's graphics settings, a resource the game sets from its settings menu: what each costly effect may
/// cost. They change how much the frame costs, never what the scene looks like: the look is the game's
/// ([`Bloom`](crate::Bloom)'s intensity, [`Shadows`](crate::Shadows), [`Exposure`](crate::Exposure),
/// [`Tonemapping`](crate::Tonemapping)).
///
/// A [`QualityPreset`] gives every effect at once; the player may then change any of them, which makes a custom
/// profile ([`preset`](Self::preset) gives `None`). Every change takes effect at the next frame, the renderer
/// making again what it must (the anti-aliasing's images, the bloom's levels, the tiles' lists, the shadows'
/// and the reflections' images). Without the resource, [`QualityPreset::DEFAULT`]'s.
///
/// It reads and writes as RON, for the game to keep the player's choice in its settings file. A game keeps the
/// preset's name when [`preset`](Self::preset) gives one, so that the player follows the preset as later versions
/// refine it; a custom profile is kept whole, and options it lacks, added since, take their default.
///
/// ```
/// use fresnel_ecs::World;
/// use fresnel_render::{AntiAliasing, QualityPreset, RenderQuality};
///
/// let mut world = World::new();
/// // High, but with SMAA: the player's own profile.
/// let quality = RenderQuality {
///     anti_aliasing: AntiAliasing::Smaa,
///     ..QualityPreset::High.quality()
/// };
/// assert_eq!(quality.preset(), None);
/// world.insert_resource(quality);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RenderQuality {
    /// What smooths sprites' edges and steadies their detail.
    pub anti_aliasing: AntiAliasing,
    /// The resolution of the bloom's finest copy, or `None` for no bloom at all: no pass runs, the scene shows
    /// without its glow.
    pub bloom: Option<BloomResolution>,
    /// How many point lights the frame and each tile of the screen take.
    pub light_culling: LightCulling,
    /// What the shadows may cost, or `None` for no shadows at all: no pass runs, every light passes through what
    /// stands in its way.
    pub shadows: Option<ShadowQuality>,
    /// Whether [`Decal`](crate::Decal)s lay their relief over the surfaces they land on, which costs a copy of the
    /// G-buffer's normals in frames drawing one (8 bytes a pixel); without it, they keep the surface's relief and
    /// bring their color, roughness, metallic, ambient occlusion and glow alone. The decals drawn stay the game's.
    pub decal_relief: bool,
    /// What the light seen in the mist of the [`Fog`](crate::Fog) volumes may cost, or `None` to find the mist in
    /// closed form, lit by the ambient light alone: no glow around the lights in it but the bloom's, no shafts.
    pub volumetric_fog: Option<VolumetricFogQuality>,
    /// What the screen-space reflections may cost, or `None` for surfaces to reflect the ambient light and the
    /// lights' highlights alone: no pass runs, no image is kept.
    pub reflections: Option<ReflectionQuality>,
}

impl RenderQuality {
    /// The preset these settings are, or `None` for a custom profile.
    #[must_use]
    pub fn preset(&self) -> Option<QualityPreset> {
        QualityPreset::ALL
            .into_iter()
            .find(|preset| preset.quality() == *self)
    }
}

impl Default for RenderQuality {
    /// [`QualityPreset::DEFAULT`]'s.
    fn default() -> Self {
        QualityPreset::DEFAULT.quality()
    }
}

impl Resource for RenderQuality {}

impl fmt::Display for RenderQuality {
    /// As the profiling overlay and the logs show it: the preset or `Custom`, then each effect but the shadows, the
    /// volumetric fog and the reflections, which show on lines of their own ([`ShadowQuality`]'s,
    /// [`VolumetricFogQuality`]'s, [`ReflectionQuality`]'s), and the decals' relief, in a line of at most 50
    /// characters.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.preset() {
            Some(preset) => write!(formatter, "{preset}")?,
            None => formatter.write_str("Custom")?,
        }
        let bloom = match self.bloom {
            Some(BloomResolution::Half) => "1/2",
            Some(BloomResolution::Quarter) => "1/4",
            None => "off",
        };
        let culling = &self.light_culling;
        write!(
            formatter,
            " ({}, bloom {bloom}, lights {}/{}{})",
            self.anti_aliasing,
            culling.max_lights,
            culling.max_lights_per_tile,
            if culling.is_enabled { "" } else { " unculled" },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_preset_is_recognised() {
        for preset in QualityPreset::ALL {
            assert_eq!(preset.quality().preset(), Some(preset));
        }
    }

    #[test]
    fn the_default_is_the_default_preset_and_each_effect_s_default() {
        let quality = RenderQuality::default();
        assert_eq!(quality.preset(), Some(QualityPreset::DEFAULT));
        assert_eq!(quality.anti_aliasing, AntiAliasing::default());
        assert_eq!(quality.bloom, Some(BloomResolution::default()));
        assert_eq!(quality.light_culling, LightCulling::default());
        assert_eq!(quality.shadows, Some(ShadowQuality::default()));
        assert!(quality.decal_relief);
        assert_eq!(
            quality.volumetric_fog,
            Some(VolumetricFogQuality::default())
        );
        assert_eq!(quality.reflections, Some(ReflectionQuality::default()));
    }

    #[test]
    fn only_low_reflects_the_ambient_light_alone() {
        for preset in QualityPreset::ALL {
            assert_eq!(
                preset.quality().reflections.is_none(),
                preset == QualityPreset::Low,
                "{preset}"
            );
        }
    }

    #[test]
    fn only_low_finds_the_mist_in_closed_form() {
        for preset in QualityPreset::ALL {
            assert_eq!(
                preset.quality().volumetric_fog.is_none(),
                preset == QualityPreset::Low,
                "{preset}"
            );
        }
    }

    #[test]
    fn only_low_keeps_decals_flat() {
        for preset in QualityPreset::ALL {
            assert_eq!(
                preset.quality().decal_relief,
                preset != QualityPreset::Low,
                "{preset}"
            );
        }
    }

    #[test]
    fn presets_cost_more_from_low_to_ultra() {
        let lights = |preset: QualityPreset| preset.quality().light_culling;
        for pair in QualityPreset::ALL.windows(2) {
            let (cheaper, finer) = (lights(pair[0]), lights(pair[1]));
            assert!(cheaper.max_lights <= finer.max_lights);
            assert!(cheaper.max_lights_per_tile <= finer.max_lights_per_tile);
            let shadows = |preset: QualityPreset| {
                preset
                    .quality()
                    .shadows
                    .expect("every preset casts shadows")
            };
            let (cheaper, finer) = (shadows(pair[0]), shadows(pair[1]));
            assert!(cheaper.steps <= finer.steps);
            assert!(cheaper.max_lights <= finer.max_lights);
            assert!(cheaper.resolution.scale() >= finer.resolution.scale());
            assert!(cheaper.sun_map_px <= finer.sun_map_px);
            assert!(cheaper.point_map_px <= finer.point_map_px);
            let cells = |preset: QualityPreset| {
                preset
                    .quality()
                    .volumetric_fog
                    .map_or(0, |fog| fog.cells().element_product())
            };
            assert!(cells(pair[0]) <= cells(pair[1]));
            let reflections = |preset: QualityPreset| preset.quality().reflections;
            if let (Some(cheaper), Some(finer)) = (reflections(pair[0]), reflections(pair[1])) {
                assert!(cheaper.steps <= finer.steps);
                assert!(cheaper.resolution.scale() >= finer.resolution.scale());
            }
        }
    }

    #[test]
    fn every_preset_casts_shadows_within_the_channels() {
        for preset in QualityPreset::ALL {
            let shadows = preset
                .quality()
                .shadows
                .expect("every preset casts shadows");
            assert!(
                (1..=MAX_SHADOWED_LIGHTS).contains(&shadows.max_lights),
                "{preset}"
            );
            assert!(shadows.steps >= 1, "{preset}");
        }
    }

    #[test]
    fn the_shadows_describe_themselves_in_a_line() {
        let shadows = |preset: QualityPreset| {
            preset
                .quality()
                .shadows
                .expect("every preset casts shadows")
        };
        assert_eq!(
            shadows(QualityPreset::High).to_string(),
            "1/2, 16 steps, 4 lights, maps 2048/512"
        );
        assert_eq!(
            shadows(QualityPreset::Ultra).to_string(),
            "full, 24 steps, 4 lights, maps 4096/512"
        );
    }

    #[test]
    fn changing_an_effect_makes_a_custom_profile() {
        let quality = RenderQuality {
            bloom: None,
            ..QualityPreset::Low.quality()
        };
        assert_eq!(quality.preset(), None);
        assert_eq!(
            quality.to_string(),
            "Custom (FXAA, bloom off, lights 1024/64)"
        );
    }

    #[test]
    fn the_description_fits_the_overlay() {
        let finest = RenderQuality {
            light_culling: LightCulling {
                is_enabled: false,
                ..QualityPreset::Ultra.quality().light_culling
            },
            ..QualityPreset::Ultra.quality()
        };
        assert!(finest.to_string().len() <= 50, "{finest}");
        assert_eq!(
            QualityPreset::High.quality().to_string(),
            "High (TAA, bloom 1/2, lights 4096/256)"
        );
    }

    #[test]
    fn a_profile_reads_back_as_written() {
        let quality = RenderQuality {
            anti_aliasing: AntiAliasing::Smaa,
            bloom: None,
            ..QualityPreset::Ultra.quality()
        };
        let text = ron::to_string(&quality).expect("the settings write as RON");
        let read: RenderQuality = ron::from_str(&text).expect("the settings read back");
        assert_eq!(read, quality);
    }

    #[test]
    fn options_a_profile_lacks_take_their_default() {
        let quality: RenderQuality =
            ron::from_str("(anti_aliasing: Fxaa)").expect("a profile of one option reads");
        assert_eq!(
            quality,
            RenderQuality {
                anti_aliasing: AntiAliasing::Fxaa,
                ..RenderQuality::default()
            }
        );
    }
}
