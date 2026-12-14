//! Shadows: the static models' meshes drawn into shadow maps (ADR 0061), and everything else found in screen space:
//! each pixel looks towards the lights casting shadows through the depth of what the camera sees, and is in shadow
//! when something stands in front of the way (ADR 0052, ADR 0053). Every light casting shadows casts them wherever it
//! lights, each place of the world casting those of the lights lighting it most (ADR 0083).

use std::fmt;

use fresnel_ecs::Resource;
use serde::{Deserialize, Serialize};

/// The most lights casting shadows at one place, the directional light included: one channel each of the shadow
/// pass's images (`shadow_pass.rs`). Any number of them cast shadows on the screen at once, each where it lights
/// (ADR 0083).
pub const MAX_SHADOWED_LIGHTS: u32 = 4;

/// How sprites cast shadows, a resource of the game: the look of the shadows of the directional light and of the
/// [`PointLight`](crate::PointLight)s, [`SpotLight`](crate::SpotLight)s and [`AreaLight`](crate::AreaLight)s
/// that [cast shadows](crate::PointLight::casts_shadows).
///
/// What a static model renders and collides casts its shadows through its mesh, exported from Blender (ADR 0061):
/// exactly, wherever the camera looks. Everything else (characters, animated models, decor, plain sprites) exists
/// only as seen from the camera: each pixel looks towards the light through the depth of what the frame shows, and
/// is in shadow when something stands in front of the way, between its front and its back. Packed sprites know
/// where their back is (their back depth layer); for plain sprites it is taken to be
/// [`thickness_m`](Self::thickness_m) behind their front. Something hidden behind one nearer sprite (a pillar behind
/// a character passing in front of it) still casts its shadow; what the camera does not see further casts nothing
/// in screen space: something out of the screen, or behind two nearer surfaces.
///
/// What the shadows cost, how many lights cast them at one place, and whether the player turned them off, are the
/// player's settings: [`RenderQuality`](crate::RenderQuality)'s `shadows`. Without the resource,
/// [`Shadows::default`].
///
/// ```
/// use fresnel_ecs::World;
/// use fresnel_render::Shadows;
///
/// let mut world = World::new();
/// // A sunset: longer shadows.
/// world.insert_resource(Shadows {
///     sun_reach_m: 10.0,
///     ..Shadows::default()
/// });
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadows {
    /// Meters behind the front of what the camera sees that it is taken to fill, where its back is unknown (plain
    /// sprites): what a way passing further behind it misses. Too thin, light leaks behind thick props; too thick,
    /// thin ones (a post, a leg) cast shadows as long as walls behind them.
    pub thickness_m: f32,
    /// Meters a pixel looks towards the directional light: the longest shadow it casts. A caster of height `h`
    /// under a light at elevation `e` needs `h / sin(e)`.
    pub sun_reach_m: f32,
}

impl Shadows {
    /// Default [`thickness_m`](Self::thickness_m): about a pillar's or a character's depth.
    pub const DEFAULT_THICKNESS_M: f32 = 0.5;
    /// Default [`sun_reach_m`](Self::sun_reach_m): a 3 m pillar's whole shadow under a sun 30° high.
    pub const DEFAULT_SUN_REACH_M: f32 = 6.0;
}

impl Default for Shadows {
    /// [`DEFAULT_THICKNESS_M`](Self::DEFAULT_THICKNESS_M) where the sprites do not say,
    /// [`DEFAULT_SUN_REACH_M`](Self::DEFAULT_SUN_REACH_M).
    fn default() -> Self {
        Self {
            thickness_m: Self::DEFAULT_THICKNESS_M,
            sun_reach_m: Self::DEFAULT_SUN_REACH_M,
        }
    }
}

impl Resource for Shadows {}

/// What the shadows may cost, a setting of [`RenderQuality`](crate::RenderQuality): `None` there turns them off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShadowQuality {
    /// The resolution the shadows are found at, then brought to the screen's.
    pub resolution: ShadowResolution,
    /// Depths read along each way towards a light, at least 1: more finds thinner casters far from what they
    /// shadow, and costs more.
    pub steps: u32,
    /// Lights casting shadows at one place, from 1 to [`MAX_SHADOWED_LIGHTS`], the directional light included: those
    /// lighting it most, unshadowed, whichever way its surfaces face. Each costs as much as the others there; the
    /// others' light passes through what stands in its way. Every light casting shadows keeps casting them elsewhere,
    /// wherever it is among a place's strongest (ADR 0083).
    pub max_lights: u32,
    /// Pixels along each side of the directional light's shadow map, which spans every mesh casting shadows: finer
    /// edges, more memory (4 bytes a pixel).
    pub sun_map_px: u32,
    /// Pixels along each side of each of the six faces of a point light's shadow map: finer edges, more memory
    /// (4 bytes a pixel, for each light casting shadows in view: 6 MB a point light at 512).
    pub point_map_px: u32,
}

impl ShadowQuality {
    /// Default [`steps`](Self::steps): High's.
    pub const DEFAULT_STEPS: u32 = 16;
    /// Default [`sun_map_px`](Self::sun_map_px): High's, a texel under a centimeter across a 16 m course.
    pub const DEFAULT_SUN_MAP_PX: u32 = 2_048;
    /// Default [`point_map_px`](Self::point_map_px): High's, a texel of 4 mm at 1 m from the light.
    pub const DEFAULT_POINT_MAP_PX: u32 = 512;
}

impl Default for ShadowQuality {
    /// Half the resolution, [`DEFAULT_STEPS`](Self::DEFAULT_STEPS), [`MAX_SHADOWED_LIGHTS`], the default maps:
    /// High's.
    fn default() -> Self {
        Self {
            resolution: ShadowResolution::default(),
            steps: Self::DEFAULT_STEPS,
            max_lights: MAX_SHADOWED_LIGHTS,
            sun_map_px: Self::DEFAULT_SUN_MAP_PX,
            point_map_px: Self::DEFAULT_POINT_MAP_PX,
        }
    }
}

impl fmt::Display for ShadowQuality {
    /// As the profiling overlay and the logs show it: the resolution, the steps, the lights and the maps' sides.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let resolution = match self.resolution {
            ShadowResolution::Half => "1/2",
            ShadowResolution::Full => "full",
        };
        write!(
            formatter,
            "{resolution}, {} steps, {} lights, maps {}/{}",
            self.steps, self.max_lights, self.sun_map_px, self.point_map_px
        )
    }
}

/// The resolution the shadows are found at, which sets most of what they cost: a setting of [`ShadowQuality`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShadowResolution {
    /// Half of the screen's width and height: a quarter of the cost; the casters thinner than two pixels count
    /// as two pixels wide, and the shadows within a pixel or two of a silhouette change a little as the camera moves
    /// (`docs/architecture/rendering.md#steadiness`).
    #[default]
    Half,
    /// The screen's: every pixel looks towards the lights.
    Full,
}

impl ShadowResolution {
    /// Pixels of the screen along each side of a pixel of the shadows.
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
    fn half_the_resolution_is_a_pixel_of_the_shadows_per_two_of_the_screen() {
        assert_eq!(ShadowResolution::Half.scale(), 2);
        assert_eq!(ShadowResolution::Full.scale(), 1);
    }

    #[test]
    fn the_default_casts_every_shadow_it_can() {
        assert_eq!(ShadowQuality::default().max_lights, MAX_SHADOWED_LIGHTS);
    }
}
