//! The lights of the world, in physical units (ADR 0043, ADR 0079): point lights, spot lights, area lights, the sun
//! or moon, the sky's and ground's ambient light.

use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2, FRAC_PI_4, PI};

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
        bulb_intensity_cd(self.color, self.intensity_lm)
    }
}

/// The luminous intensity of a bare bulb of `color` giving `intensity_lm` lumens, in candelas, per color component:
/// its power spread over the whole sphere.
fn bulb_intensity_cd(color: Color, intensity_lm: f32) -> Vec3 {
    color.to_vec3() * (intensity_lm / (4.0 * PI))
}

/// A light shining from a point into a cone, at the entity's [`Position`](fresnel_app::Position): a street lamp, a
/// projector, a lantern held towards the hole. Entities without a `Position` give no light.
///
/// It is a [`PointLight`] whose cone masks its light, as Blender's spot lights (ADR 0079): along its axis, a spot of
/// 800 lm lights exactly as a bare bulb of 800 lm, and narrowing the cone darkens nothing inside it. Its
/// [`intensity_lm`](Self::intensity_lm) is therefore the bulb's, not the light the cone lets out: a narrow spot gives
/// far less light in all than a bulb of the same lumens. Its range, its moving smoothly between ticks and its
/// shadows are a point light's.
///
/// ```
/// use fresnel_app::Position;
/// use fresnel_core::math::Vec3;
/// use fresnel_ecs::World;
/// use fresnel_render::{Color, SpotLight};
///
/// let mut world = World::new();
/// // A street lamp 3 m up, shining straight down in a cone of 60°, its edge soft.
/// let lamp = SpotLight::new(Color::new(1.0, 0.8, 0.6), 1_500.0, 6.0)
///     .with_cone(60_f32.to_radians(), 0.3)
///     .with_shadows();
/// world.spawn((Position::new(Vec3::new(2.0, 1.0, 3.0)), lamp));
/// // A projector on the ground, aimed at a wall towards +Y, 30° up.
/// let projector = SpotLight::new(Color::WHITE, 800.0, 10.0).aimed(0.0, 30_f32.to_radians());
/// world.spawn((Position::new(Vec3::ZERO), projector));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpotLight {
    /// The light's color, linear; its brightness is [`intensity_lm`](Self::intensity_lm).
    pub color: Color,
    /// Luminous power of the bulb, in lumens, as if bare: what light bulbs are sold by. The cone keeps the share of
    /// it outside the cone dark.
    pub intensity_lm: f32,
    /// Meters beyond which the light lights nothing, above 0: its light fades out smoothly before, as a point
    /// light's.
    pub range_m: f32,
    /// The cone's full angle, in radians, from 0 to π (a half-space): Blender's *Spot Size*.
    pub cone_angle: f32,
    /// How soft the cone's edge is, from 0, hard, to 1, fading from the axis on: Blender's *Blend*.
    pub cone_blend: f32,
    /// Where the light shines, in radians, like a compass heading seen from above: 0 is towards +Y, π/2 towards
    /// +X, as the camera's yaw.
    pub aim_heading: f32,
    /// How high it shines above the horizon, in radians: 0 along the horizon, −π/2 straight down.
    pub aim_elevation: f32,
    /// Whether what stands between the light and a surface keeps its light off the surface, as
    /// [`Shadows`](crate::Shadows) says. Off by default.
    pub casts_shadows: bool,
}

impl Component for SpotLight {}

impl SpotLight {
    /// Default [`cone_angle`](Self::cone_angle): 45°, Blender's.
    pub const DEFAULT_CONE_ANGLE: f32 = FRAC_PI_4;
    /// Default [`cone_blend`](Self::cone_blend): Blender's.
    pub const DEFAULT_CONE_BLEND: f32 = 0.15;
    /// Default [`aim_elevation`](Self::aim_elevation): straight down.
    pub const STRAIGHT_DOWN: f32 = STRAIGHT_DOWN;

    /// A light of `color`, giving `intensity_lm` lumens, reaching `range_m` meters, without shadows, shining
    /// straight down in Blender's default cone: 45°, its edge blended over 0.15.
    #[must_use]
    pub const fn new(color: Color, intensity_lm: f32, range_m: f32) -> Self {
        Self {
            color,
            intensity_lm,
            range_m,
            cone_angle: Self::DEFAULT_CONE_ANGLE,
            cone_blend: Self::DEFAULT_CONE_BLEND,
            aim_heading: 0.0,
            aim_elevation: STRAIGHT_DOWN,
            casts_shadows: false,
        }
    }

    /// The same light, in a cone of `cone_angle` radians (its full angle) whose edge blends over `cone_blend`.
    #[must_use]
    pub const fn with_cone(self, cone_angle: f32, cone_blend: f32) -> Self {
        Self {
            cone_angle,
            cone_blend,
            ..self
        }
    }

    /// The same light, shining towards `aim_heading` and `aim_elevation`, in radians.
    #[must_use]
    pub const fn aimed(self, aim_heading: f32, aim_elevation: f32) -> Self {
        Self {
            aim_heading,
            aim_elevation,
            ..self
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

    /// The way the light shines: a unit vector of the world, its cone's axis.
    #[must_use]
    pub fn aim(&self) -> Vec3 {
        heading_elevation_direction(self.aim_heading, self.aim_elevation)
    }

    /// The share of its light the cone lets out towards `direction`, a unit vector from the light: 1 within the
    /// cone, 0 outside, blending across its edge.
    #[must_use]
    pub fn cone_mask(&self, direction: Vec3) -> f32 {
        self.cone().mask(self.aim().dot(direction))
    }

    /// The bulb's luminous intensity in every direction, in candelas, per color component, before the cone masks it.
    pub(crate) fn intensity_cd(&self) -> Vec3 {
        bulb_intensity_cd(self.color, self.intensity_lm)
    }

    /// Its cone, as the lighting computes it.
    pub(crate) fn cone(&self) -> SpotCone {
        SpotCone::new(self.cone_angle, self.cone_blend)
    }
}

/// The elevation of a light aimed straight down, in radians: spot and area lights' default, and decals'.
pub(crate) const STRAIGHT_DOWN: f32 = -FRAC_PI_2;

/// Smallest width of a spot's edge, in the cosine of the angle from its axis: a blend of 0 gives a hard edge, a
/// millionth of the cosine wide, without dividing by zero.
const MIN_EDGE_WIDTH: f32 = 1e-6;

/// A spot light's cone as the lighting computes it (`spot_cone` in `shaders/lighting.wgsl`): Blender's edge,
/// `smoothstep((cos θ − cos(angle / 2)) / ((1 − cos(angle / 2)) · blend))`, θ the angle from the axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SpotCone {
    /// The cosine of the cone's half angle: where its edge ends.
    pub(crate) cos_half_angle: f32,
    /// One over the width of its edge, in the cosine of the angle from the axis.
    pub(crate) edge_scale: f32,
}

impl SpotCone {
    /// The cone of `angle` radians (its full angle, taken from 0 to π) blended over `blend` (from 0 to 1).
    fn new(angle: f32, blend: f32) -> Self {
        let cos_half_angle = (0.5 * angle.clamp(0.0, PI)).cos();
        let edge_width = (1.0 - cos_half_angle) * blend.clamp(0.0, 1.0);
        Self {
            cos_half_angle,
            edge_scale: 1.0 / edge_width.max(MIN_EDGE_WIDTH),
        }
    }

    /// The share of the light let out at `cos_angle`, the cosine of the angle from the axis.
    pub(crate) fn mask(self, cos_angle: f32) -> f32 {
        let edge = ((cos_angle - self.cos_half_angle) * self.edge_scale).clamp(0.0, 1.0);
        edge * edge * (3.0 - 2.0 * edge)
    }

    /// The smallest sphere holding the cone from `apex` along `axis` (a unit vector) cut at `range_m`: its center
    /// and radius (`spot_bounds` in `shaders/light_tiles.wgsl`). Narrower than a right angle, it passes through the
    /// apex and the rim; wider, the rim is its equator.
    pub(crate) fn bounds(self, apex: Vec3, axis: Vec3, range_m: f32) -> (Vec3, f32) {
        let cos_half_angle = self.cos_half_angle.max(0.0);
        let (offset, radius) = if cos_half_angle < FRAC_1_SQRT_2 {
            let sin_half_angle = (1.0 - cos_half_angle * cos_half_angle).sqrt();
            (range_m * cos_half_angle, range_m * sin_half_angle)
        } else {
            let radius = range_m / (2.0 * cos_half_angle);
            (radius, radius)
        };
        (apex + axis * offset, radius)
    }
}

/// A light shining from a rectangle on one of its sides, at the entity's [`Position`](fresnel_app::Position), the
/// rectangle's center: a window, a neon strip, a glowing panel. Entities without a `Position` give no light.
///
/// Its light is soft, and polished surfaces reflect it as the long highlight of its shape (ADR 0079). It is
/// Blender's area light, a rectangle with *Normalize* on: [`intensity_lm`](Self::intensity_lm) is what the whole
/// rectangle sends out, so that enlarging it spreads the same light over more surface. Its width stays horizontal,
/// along the right of where it shines, so that a window in a wall stands upright. It costs several times a point
/// light per pixel: keep it for the lights a scene is built around.
///
/// Its range, its moving smoothly between ticks and its shadows are a point light's, its range measured from the
/// rectangle's nearest point; its shadows are cast from its center.
///
/// ```
/// use fresnel_app::Position;
/// use fresnel_core::math::Vec3;
/// use fresnel_ecs::World;
/// use fresnel_render::{AreaLight, Color, Sprite};
///
/// let mut world = World::new();
/// // A ceiling panel of 1 × 0.5 m, 3 m up, shining straight down.
/// let panel = AreaLight::new(Color::WHITE, 2_000.0, 6.0, 1.0, 0.5);
/// world.spawn((Position::new(Vec3::new(2.0, 1.0, 3.0)), panel));
/// // A window in a wall, 1 m wide and 1.5 m high, lighting the room towards +X.
/// let window = AreaLight::new(Color::new(0.8, 0.9, 1.0), 5_000.0, 8.0, 1.0, 1.5)
///     .aimed(90_f32.to_radians(), 0.0)
///     .with_shadows();
/// world.spawn((Position::new(Vec3::new(0.0, 2.0, 1.2)), window));
/// // The sprite drawing the panel glows as bright as the light it gives.
/// let luminance = panel.luminance_nits();
/// assert!((luminance - 2_000.0 / (std::f32::consts::PI * 0.5)).abs() < 1e-2);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AreaLight {
    /// The light's color, linear; its brightness is [`intensity_lm`](Self::intensity_lm).
    pub color: Color,
    /// Luminous flux the whole rectangle sends out, in lumens: Blender's power with *Normalize* on, times 683.
    pub intensity_lm: f32,
    /// Meters from the rectangle beyond which the light lights nothing, above 0: its light fades out smoothly
    /// before, as a point light's.
    pub range_m: f32,
    /// The rectangle's width, in meters, above 0: horizontal, along the right of its aim's heading.
    pub width_m: f32,
    /// The rectangle's height, in meters, above 0: across its width.
    pub height_m: f32,
    /// Where its lit side faces, in radians, like a compass heading seen from above: 0 is towards +Y, π/2 towards
    /// +X, as the camera's yaw.
    pub aim_heading: f32,
    /// How high its lit side faces above the horizon, in radians: 0 along the horizon (a window), −π/2 straight
    /// down (a ceiling panel).
    pub aim_elevation: f32,
    /// Whether what stands between the light and a surface keeps its light off the surface, as
    /// [`Shadows`](crate::Shadows) says. Off by default.
    pub casts_shadows: bool,
}

impl Component for AreaLight {}

impl AreaLight {
    /// A rectangle of `width_m` by `height_m` meters, of `color`, sending out `intensity_lm` lumens, reaching
    /// `range_m` meters, without shadows, shining straight down.
    #[must_use]
    pub const fn new(
        color: Color,
        intensity_lm: f32,
        range_m: f32,
        width_m: f32,
        height_m: f32,
    ) -> Self {
        Self {
            color,
            intensity_lm,
            range_m,
            width_m,
            height_m,
            aim_heading: 0.0,
            aim_elevation: STRAIGHT_DOWN,
            casts_shadows: false,
        }
    }

    /// The same light, its lit side facing `aim_heading` and `aim_elevation`, in radians.
    #[must_use]
    pub const fn aimed(self, aim_heading: f32, aim_elevation: f32) -> Self {
        Self {
            aim_heading,
            aim_elevation,
            ..self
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

    /// The way its lit side faces: a unit vector of the world, the rectangle's normal.
    #[must_use]
    pub fn aim(&self) -> Vec3 {
        heading_elevation_direction(self.aim_heading, self.aim_elevation)
    }

    /// The way its width runs: a horizontal unit vector of the world, the right of its aim's heading.
    #[must_use]
    pub fn right(&self) -> Vec3 {
        heading_right(self.aim_heading)
    }

    /// Its luminance, in candelas per square meter (nits): the same over its lit side, in every direction. A
    /// sprite drawing it glows as bright with it as its [`emission_nits`](crate::Sprite::emission_nits).
    #[must_use]
    pub fn luminance_nits(&self) -> f32 {
        let (width_m, height_m) = self.sides_m();
        self.intensity_lm / (PI * width_m * height_m)
    }

    /// Its luminous intensity along its normal, in candelas, per color component: its luminance times its area,
    /// whatever its size. It falls with the cosine away from the normal.
    pub(crate) fn intensity_cd(&self) -> Vec3 {
        self.color.to_vec3() * (self.intensity_lm / PI)
    }

    /// Half its width and half its height, as vectors of the world from its center: their cross product faces its
    /// lit side.
    pub(crate) fn half_sides(&self) -> (Vec3, Vec3) {
        let (width_m, height_m) = self.sides_m();
        let right = self.right();
        (
            right * (0.5 * width_m),
            self.aim().cross(right) * (0.5 * height_m),
        )
    }

    /// Its width and height, in meters, at least [`MIN_AREA_SIDE_M`].
    fn sides_m(&self) -> (f32, f32) {
        (
            self.width_m.max(MIN_AREA_SIDE_M),
            self.height_m.max(MIN_AREA_SIDE_M),
        )
    }
}

/// Smallest side of an area light, in meters: a millimeter, so that its luminance stays finite.
const MIN_AREA_SIDE_M: f32 = 0.001;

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
        heading_elevation_direction(self.heading, self.elevation)
    }
}

/// The unit vector of the world towards `heading` (radians, 0 towards +Y, π/2 towards +X) and `elevation` (radians
/// above the horizon).
pub(crate) fn heading_elevation_direction(heading: f32, elevation: f32) -> Vec3 {
    let (heading_sin, heading_cos) = heading.sin_cos();
    let (elevation_sin, elevation_cos) = elevation.sin_cos();
    Vec3::new(
        heading_sin * elevation_cos,
        heading_cos * elevation_cos,
        elevation_sin,
    )
}

/// The right of the compass `heading`, in radians, seen from above: a horizontal unit vector of the world, +X for a
/// heading of 0 (towards +Y).
pub(crate) fn heading_right(heading: f32) -> Vec3 {
    let (heading_sin, heading_cos) = heading.sin_cos();
    Vec3::new(heading_cos, -heading_sin, 0.0)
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
    fn a_spot_light_is_a_bulb_its_cone_masks() {
        let color = Color::new(1.0, 0.5, 0.0);
        let spot = SpotLight::new(color, 800.0, 8.0);
        assert_eq!(
            spot.intensity_cd(),
            PointLight::new(color, 800.0, 8.0).intensity_cd()
        );
        assert!(spot.aim().abs_diff_eq(Vec3::NEG_Z, TOLERANCE));
        assert!((spot.cone_mask(Vec3::NEG_Z) - 1.0).abs() < TOLERANCE);
        assert!(spot.cone_mask(Vec3::X).abs() < TOLERANCE);
        assert!(spot.cone_mask(Vec3::Z).abs() < TOLERANCE);
    }

    /// The unit vector at `angle` radians from straight down, towards +X.
    fn from_down(angle: f32) -> Vec3 {
        Vec3::new(angle.sin(), 0.0, -angle.cos())
    }

    #[test]
    fn a_spot_light_s_edge_is_blender_s() {
        // A cone of 90°, its edge blended over half its cosine's span: 1 inside the edge, 0 past the cone, a half
        // halfway along the edge in cosine.
        let spot = SpotLight::new(Color::WHITE, 800.0, 8.0).with_cone(FRAC_PI_2, 0.5);
        let outer = FRAC_PI_4.cos();
        let inner = outer + (1.0 - outer) * 0.5;
        let middle = 0.5 * (outer + inner);
        assert!((spot.cone_mask(from_down(inner.acos() - 0.01)) - 1.0).abs() < TOLERANCE);
        assert!((spot.cone_mask(from_down(middle.acos())) - 0.5).abs() < 1e-4);
        assert!(spot.cone_mask(from_down(FRAC_PI_4 + 0.01)).abs() < TOLERANCE);
    }

    #[test]
    fn a_spot_light_without_blend_has_a_hard_edge() {
        let spot = SpotLight::new(Color::WHITE, 800.0, 8.0).with_cone(FRAC_PI_2, 0.0);
        let just = 1e-3;
        assert!((spot.cone_mask(from_down(FRAC_PI_4 - just)) - 1.0).abs() < TOLERANCE);
        assert!(spot.cone_mask(from_down(FRAC_PI_4 + just)).abs() < TOLERANCE);
    }

    #[test]
    fn a_spot_light_s_cone_reaches_a_half_space_at_most() {
        let spot = SpotLight::new(Color::WHITE, 800.0, 8.0).with_cone(2.0 * PI, 0.0);
        assert!((spot.cone_mask(from_down(FRAC_PI_2 - 0.01)) - 1.0).abs() < TOLERANCE);
        assert!(spot.cone_mask(from_down(FRAC_PI_2 + 0.01)).abs() < TOLERANCE);
    }

    #[test]
    fn a_spot_light_s_sphere_holds_its_cone_and_no_more() {
        let apex = Vec3::new(1.0, 2.0, 3.0);
        let range_m = 4.0;
        for degrees in [1.0_f32, 30.0, 89.0, 90.0, 91.0, 120.0, 179.0, 180.0] {
            let spot =
                SpotLight::new(Color::WHITE, 800.0, range_m).with_cone(degrees.to_radians(), 0.0);
            let half = 0.5 * spot.cone_angle;
            let (center, radius) = spot.cone().bounds(apex, spot.aim(), range_m);
            // The apex, the rim and the cap's points between the axis and the rim, cut at the range.
            let mut farthest = center.distance(apex);
            for step in 0..=16 {
                let angle = half * step as f32 / 16.0;
                farthest = farthest.max(center.distance(apex + from_down(angle) * range_m));
            }
            assert!(farthest <= radius + TOLERANCE, "{degrees}°: holds the cone");
            assert!(
                farthest >= radius - TOLERANCE,
                "{degrees}°: as small as it can be"
            );
            assert!(
                radius <= range_m + TOLERANCE,
                "{degrees}°: no larger than a point light's"
            );
        }
    }

    #[test]
    fn a_spot_light_aims_as_a_directional_light_shines_from() {
        let spot = SpotLight::new(Color::WHITE, 800.0, 8.0).aimed(FRAC_PI_2, 0.0);
        assert!(spot.aim().abs_diff_eq(Vec3::X, TOLERANCE));
    }

    #[test]
    fn an_area_light_spreads_its_lumens_over_its_surface() {
        let color = Color::new(1.0, 0.5, 0.0);
        let small = AreaLight::new(color, 1_000.0, 5.0, 1.0, 0.5);
        let large = AreaLight::new(color, 1_000.0, 5.0, 2.0, 1.0);
        // Φ / (π · width · height): the same light from four times the surface, four times less bright.
        assert!((small.luminance_nits() - 1_000.0 / (PI * 0.5)).abs() < 1e-2);
        assert!((small.luminance_nits() / large.luminance_nits() - 4.0).abs() < TOLERANCE);
        // Its intensity along its normal is its luminance times its area: the same for both.
        assert_eq!(small.intensity_cd(), large.intensity_cd());
        let area = 0.5;
        assert!(
            small
                .intensity_cd()
                .abs_diff_eq(color.to_vec3() * small.luminance_nits() * area, 1e-2)
        );
        // A rectangle without a side stays finite.
        assert!(
            AreaLight::new(color, 1.0, 1.0, 0.0, 0.0)
                .luminance_nits()
                .is_finite()
        );
    }

    #[test]
    fn an_area_light_s_width_stays_horizontal_and_its_sides_face_its_aim() {
        // A window facing +X: its width along −Y (the right of +X seen from above), its height upright.
        let window = AreaLight::new(Color::WHITE, 1.0, 1.0, 2.0, 1.0).aimed(FRAC_PI_2, 0.0);
        assert!(window.aim().abs_diff_eq(Vec3::X, TOLERANCE));
        let (half_width, half_height) = window.half_sides();
        assert!(half_width.abs_diff_eq(Vec3::NEG_Y, TOLERANCE));
        assert!(half_height.abs_diff_eq(Vec3::NEG_Z * 0.5, TOLERANCE));
        // A ceiling panel turns with its heading, and the sides' cross product faces its lit side.
        for heading in [0.0, 0.7, 2.0] {
            let panel =
                AreaLight::new(Color::WHITE, 1.0, 1.0, 1.0, 0.5).aimed(heading, STRAIGHT_DOWN);
            let (half_width, half_height) = panel.half_sides();
            assert!(half_width.z.abs() < TOLERANCE);
            assert!(half_width.abs_diff_eq(panel.right() * 0.5, TOLERANCE));
            let normal = half_width.cross(half_height).normalize();
            assert!(
                normal.abs_diff_eq(Vec3::NEG_Z, TOLERANCE),
                "{heading}: {normal}"
            );
        }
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
