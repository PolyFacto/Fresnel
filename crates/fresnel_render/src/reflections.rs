//! Screen-space reflections (ADR 0084): polished and wet surfaces show what stands on and around them, where the
//! screen holds it. Each pixel sends one mirror ray through the depth of what the camera sees; rough surfaces gather
//! the rays around them over a disk; the lighting reads the result as its environment's reflection, and keeps the
//! ambient light's where a ray found nothing.

use std::fmt;

use fresnel_ecs::Resource;
use serde::{Deserialize, Serialize};

/// How surfaces reflect what the screen shows, a resource of the game: the look of the reflections in polished
/// metal, wet stone and water.
///
/// A surface reflects by its roughness and metallic alone: polished metal mirrors the scene at full strength, a
/// polished non-metal (wet stone, water) sends back a few percent of it, so that only what glows or is brightly lit
/// shows in it, and a surface rougher than 0.6, by default, reflects the ambient light alone. A wet floor is a
/// [`Decal`](crate::Decal) lowering the roughness. Reflections show what the camera sees and nothing else: what is
/// off the screen, behind something or facing away is not reflected, and reflections fade out towards the screen's
/// edges; the ambient light's reflection stands there.
///
/// How much of a reflection is laid, and the roughness reflections fade out at, are set by place, as the rest of
/// the look, through volumes ([`PostProcess::reflection_intensity`](crate::PostProcess::reflection_intensity) and
/// [`PostProcess::reflection_max_roughness`](crate::PostProcess::reflection_max_roughness), ADR 0080): a damp crypt
/// reflects in rougher metal than a dry hall does. How far a ray goes is the game's.
///
/// What the reflections cost, and whether the player turned them off, are the player's settings:
/// [`RenderQuality`](crate::RenderQuality)'s `reflections`. Without the resource, [`Reflections::default`].
///
/// ```
/// use fresnel_ecs::World;
/// use fresnel_render::Reflections;
///
/// let mut world = World::new();
/// // A small room: nothing further than its walls to reflect.
/// world.insert_resource(Reflections { reach_m: 6.0 });
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reflections {
    /// Meters a ray goes from the surface reflecting: what stands further is not reflected.
    pub reach_m: f32,
}

impl Reflections {
    /// Default [`reach_m`](Self::reach_m): across a hall.
    pub const DEFAULT_REACH_M: f32 = 12.0;
    /// The default intensity, the frame's without volumes naming one
    /// ([`FramePostProcess`](crate::FramePostProcess)): a reflection found is laid whole, as Blender shows it.
    pub const DEFAULT_INTENSITY: f32 = 1.0;
    /// The default roughness reflections fade out at, the frame's without volumes naming one
    /// ([`FramePostProcess`](crate::FramePostProcess)): beyond, a surface's lobe is so wide that the ambient light
    /// stands for it.
    pub const DEFAULT_MAX_ROUGHNESS: f32 = 0.6;
    /// How far under the roughness reflections fade out at they start to fade.
    pub const FADE_SPAN: f32 = 0.2;
}

impl Default for Reflections {
    /// [`DEFAULT_REACH_M`](Self::DEFAULT_REACH_M).
    fn default() -> Self {
        Self {
            reach_m: Self::DEFAULT_REACH_M,
        }
    }
}

impl Resource for Reflections {}

/// What the screen-space reflections may cost, a setting of [`RenderQuality`](crate::RenderQuality): `None` there
/// turns them off, and surfaces reflect the ambient light and the lights' highlights alone.
///
/// ```
/// use fresnel_render::{QualityPreset, ReflectionQuality, ReflectionResolution, RenderQuality};
///
/// // High, with a ray for every pixel.
/// let quality = RenderQuality {
///     reflections: Some(ReflectionQuality {
///         resolution: ReflectionResolution::Full,
///         ..ReflectionQuality::default()
///     }),
///     ..QualityPreset::High.quality()
/// };
/// assert_eq!(quality.preset(), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReflectionQuality {
    /// The resolution the rays are sent at; they are then gathered at the screen's.
    pub resolution: ReflectionResolution,
    /// The most depths read along each ray, at least 1. A ray strides over the empty parts of the screen and reads
    /// every pixel where it may meet something, so it skips nothing however small; one running out of depths (along
    /// the silhouette of something nearer, or far behind it) finds nothing, and the surface reflects the ambient
    /// light there.
    pub steps: u32,
}

impl ReflectionQuality {
    /// Default [`steps`](Self::steps): every preset's. What shows past a standing character is still found.
    pub const DEFAULT_STEPS: u32 = 128;
}

impl Default for ReflectionQuality {
    /// Half the resolution, [`DEFAULT_STEPS`](Self::DEFAULT_STEPS): Medium's and High's.
    fn default() -> Self {
        Self {
            resolution: ReflectionResolution::default(),
            steps: Self::DEFAULT_STEPS,
        }
    }
}

impl fmt::Display for ReflectionQuality {
    /// As the profiling overlay and the logs show it: the resolution and the steps.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let resolution = match self.resolution {
            ReflectionResolution::Half => "1/2",
            ReflectionResolution::Full => "full",
        };
        write!(formatter, "{resolution}, {} steps", self.steps)
    }
}

/// The resolution the reflections' rays are sent at, which sets most of what they cost: a setting of
/// [`ReflectionQuality`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReflectionResolution {
    /// Half of the screen's width and height: a ray for four pixels. The sharpest reflections lose their finest
    /// detail.
    #[default]
    Half,
    /// The screen's: a ray a pixel.
    Full,
}

impl ReflectionResolution {
    /// Pixels of the screen along each side of a pixel of the rays.
    pub(crate) fn scale(self) -> u32 {
        match self {
            Self::Half => 2,
            Self::Full => 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_the_resolution_is_a_ray_for_two_pixels_a_side() {
        assert_eq!(ReflectionResolution::Half.scale(), 2);
        assert_eq!(ReflectionResolution::Full.scale(), 1);
    }

    #[test]
    fn the_quality_describes_itself_in_a_few_characters() {
        assert_eq!(ReflectionQuality::default().to_string(), "1/2, 128 steps");
    }
}
