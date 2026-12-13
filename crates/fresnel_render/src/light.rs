//! The lights of the world, in physical units (ADR 0043): point lights, the sun or moon, the sky's and ground's
//! ambient light.

use std::f32::consts::{FRAC_PI_4, PI};

use fresnel_core::math::Vec3;
use fresnel_ecs::Component;

use crate::color::Color;
use crate::exposure::Exposure;

/// A light shining from a point in every direction, at the entity's [`Position`](fresnel_app::Position): a
/// torch, a lamp, a spell. Entities without a `Position` give no light.
///
/// It moves smoothly between two ticks, like sprites. Its light falls off with the square of the distance, and
/// fades out smoothly to nothing at [`range_m`](Self::range_m): beyond it, it lights nothing, which keeps lights
/// cheap. It passes through what stands in its way unless it [casts shadows](Self::casts_shadows), which costs
/// more: keep that for the lights the scene is lit by (torches, braziers), not for projectiles and sparks.
///
/// ```
/// use fresnel_app::Position;
/// use fresnel_core::math::Vec3;
/// use fresnel_ecs::World;
/// use fresnel_render::{Color, PointLight};
///
/// let mut world = World::new();
/// // A torch: 1.5 m up, warm, as bright as a 60 W bulb, reaching 8 m.
/// let flame = Color::new(1.0, 0.6, 0.3);
/// world.spawn((Position::new(Vec3::new(2.0, 1.0, 1.5)), PointLight::new(flame, 800.0, 8.0).with_shadows()));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointLight {
    /// The light's color, linear; its brightness is [`intensity_lm`](Self::intensity_lm).
    pub color: Color,
    /// Luminous power, in lumens: what light bulbs are sold by. A candle gives about 12 lm, a 60 W incandescent
    /// bulb 800 lm, a 100 W one 1,500 lm.
    pub intensity_lm: f32,
    /// Meters beyond which the light lights nothing, above 0: its light fades out smoothly before.
    pub range_m: f32,
    /// Whether what stands between the light and a surface keeps its light off the surface, as
    /// [`Shadows`](crate::Shadows) says. Off by default.
    pub casts_shadows: bool,
}

impl Component for PointLight {}

impl PointLight {
    /// A light of `color`, giving `intensity_lm` lumens, reaching `range_m` meters, without shadows.
    #[must_use]
    pub const fn new(color: Color, intensity_lm: f32, range_m: f32) -> Self {
        Self {
            color,
            intensity_lm,
            range_m,
            casts_shadows: false,
        }
    }

    /// The same light, casting shadows.
    #[must_use]
    pub const fn with_shadows(self) -> Self {
        Self {
            casts_shadows: true,
            ..self
        }
    }

    /// The light's luminous intensity in every direction, in candelas, per color component: its power spread
    /// over the whole sphere.
    pub(crate) fn intensity_cd(&self) -> Vec3 {
        self.color.to_vec3() * (self.intensity_lm / (4.0 * PI))
    }
}

/// Light coming from far away in one direction, the same everywhere: the sun or the moon. The renderer uses one;
/// the world may have none (a night inside).
///
/// It casts shadows, as [`Shadows`](crate::Shadows) says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DirectionalLight {
    /// The light's color, linear; its brightness is [`illuminance_lux`](Self::illuminance_lux).
    pub color: Color,
    /// Illuminance of a surface facing the light, in lux: about 100,000 for the sun at noon, 400 at sunset,
    /// 0.3 for a full moon.
    pub illuminance_lux: f32,
    /// Where the light stands, in radians, like a compass heading seen from above: 0 is towards +Y, π/2 towards
    /// +X, as the camera's yaw.
    pub heading: f32,
    /// How high the light stands above the horizon, in radians: 0 on the horizon, π/2 straight above.
    pub elevation: f32,
}

impl Component for DirectionalLight {}

impl DirectionalLight {
    /// The direction from the ground towards the light: a unit vector of the world.
    #[must_use]
    pub fn direction(&self) -> Vec3 {
        let (heading_sin, heading_cos) = self.heading.sin_cos();
        let (elevation_sin, elevation_cos) = self.elevation.sin_cos();
        Vec3::new(
            heading_sin * elevation_cos,
            heading_cos * elevation_cos,
            elevation_sin,
        )
    }
}

impl Default for DirectionalLight {
    /// White daylight of a clear morning, 10,000 lux, 45° up in the south-east (from +X −Y): from the right
    /// of the default camera, which faces +X +Y.
    fn default() -> Self {
        Self {
            color: Color::WHITE,
            illuminance_lux: DEFAULT_SUN_LUX,
            heading: 3.0 * FRAC_PI_4,
            elevation: FRAC_PI_4,
        }
    }
}

/// Illuminance of the default directional light, in lux: daylight on a clear morning.
const DEFAULT_SUN_LUX: f32 = 10_000.0;

/// The light coming from all around: the sky above, the ground below. It lights every surface, darkened where
/// the sprites' ambient occlusion says little of the surroundings is seen (inside a flute, under a barrel).
/// The renderer uses one; without any, [`AmbientLight::default`].
///
/// A surface facing up receives the sky's light, a surface facing down the ground's, one facing sideways half of
/// each. Polished surfaces reflect it too, so that metal never goes black.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AmbientLight {
    /// The sky's color, linear.
    pub sky: Color,
    /// The ground's color, linear: the sky's light bounced back.
    pub ground: Color,
    /// Illuminance of a surface facing up, under a white sky, in lux: about 10,000 under an overcast day,
    /// 1 at dusk, 0.01 on a moonless night.
    pub illuminance_lux: f32,
}

impl Component for AmbientLight {}

impl AmbientLight {
    /// White all around, as bright as exposes the base color of matte surfaces as it is at `exposure`: a world lit by
    /// it alone looks as the sprites were drawn, through the [`Tonemapping`](crate::Tonemapping) (middle tones as
    /// they are, light ones a little darker).
    #[must_use]
    pub fn neutral(exposure: Exposure) -> Self {
        Self {
            sky: Color::WHITE,
            ground: Color::WHITE,
            illuminance_lux: PI / exposure.scale(),
        }
    }
}

impl Default for AmbientLight {
    /// The [neutral](Self::neutral) light at the default [`Exposure`]: a world without lights looks as the sprites
    /// were drawn.
    fn default() -> Self {
        Self::neutral(Exposure::default())
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::*;

    /// Largest rounding error accepted on directions and intensities.
    const TOLERANCE: f32 = 1e-5;

    #[test]
    fn a_point_light_spreads_its_power_over_the_sphere() {
        let light = PointLight::new(Color::new(1.0, 0.5, 0.0), 4.0 * PI, 1.0);
        assert!(
            light
                .intensity_cd()
                .abs_diff_eq(Vec3::new(1.0, 0.5, 0.0), TOLERANCE)
        );
    }

    #[test]
    fn a_directional_light_shines_from_its_heading_and_elevation() {
        let light = |heading, elevation| DirectionalLight {
            heading,
            elevation,
            ..DirectionalLight::default()
        };
        let cases = [
            (0.0, 0.0, Vec3::Y),
            (FRAC_PI_2, 0.0, Vec3::X),
            (PI, 0.0, Vec3::NEG_Y),
            (0.0, FRAC_PI_2, Vec3::Z),
        ];
        for (heading, elevation, towards) in cases {
            assert!(
                light(heading, elevation)
                    .direction()
                    .abs_diff_eq(towards, TOLERANCE)
            );
        }
    }

    #[test]
    fn the_neutral_ambient_light_shows_base_colors_as_they_are_at_any_exposure() {
        // A matte white surface facing up reflects E / π candelas per square meter.
        for exposure in [Exposure::default(), Exposure { ev100: 10.0 }] {
            let luminance = AmbientLight::neutral(exposure).illuminance_lux / PI;
            assert!((luminance * exposure.scale() - 1.0).abs() < TOLERANCE);
        }
        assert_eq!(
            AmbientLight::default(),
            AmbientLight::neutral(Exposure::default())
        );
    }
}
