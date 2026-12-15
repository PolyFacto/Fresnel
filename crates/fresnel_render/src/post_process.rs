//! Post-processing by place (ADR 0080): what volumes carry to set the look of the frame, blended at the reference
//! point each frame into the values the renderer reads.

mod grading;
mod white_balance;

use fresnel_ecs::{Component, Resource, World};
use fresnel_volumes::{VolumeEffect, VolumeWeights, mix_field};
use serde::{Deserialize, Serialize};

use crate::bloom::Bloom;
use crate::color::Color;
use crate::exposure::Exposure;
use crate::reflections::Reflections;

pub(crate) use grading::GpuGrading;
use white_balance::{NEUTRAL_TEMPERATURE_K, NEUTRAL_TINT};

/// The look a volume gives the frame where the reference point stands in it (ADR 0080): exposure, bloom, and
/// grading as Blender's compositor does it, the same numbers giving the same picture. A component, next to a
/// [`Volume`](fresnel_volumes::Volume) on the same entity.
///
/// **Each field is optional**: a volume changes only what it names, from the engine's defaults
/// ([`FramePostProcess::default`]) or from the volumes applying before it. A game sets its look with a global volume
/// (`VolumeShape::Everywhere`); a crypt names its exposure and its grading; a red flash over everything is a global
/// volume of a higher priority, spawned for a moment.
///
/// The grading applies to the exposed light, before the [`Tonemapping`](crate::Tonemapping), in this order, as
/// Blender's nodes would: the bloom, the vignette, the white balance (*Color Balance* in *White Point* mode), the
/// color balance (*Color Balance* in *Lift/Gamma/Gain* mode), the saturation (*RGB to BW* then *Mix*); the film grain
/// comes last, on the encoded picture. To preview it in Blender, see `docs/architecture/rendering.md#output`.
///
/// Scene files write the named fields only: `PostProcess: (exposure_ev100: -0.5, temperature_k: 4500.0)`.
///
/// ```
/// use fresnel_ecs::World;
/// use fresnel_render::{Color, PostProcess};
/// use fresnel_volumes::{Volume, VolumeShape};
///
/// let mut world = World::new();
/// // The scene's look: a global volume.
/// world.spawn((
///     Volume::new(VolumeShape::Everywhere),
///     PostProcess {
///         exposure_ev100: Some(2.0),
///         bloom_intensity: Some(0.05),
///         ..PostProcess::default()
///     },
/// ));
/// // A cold, washed-out crypt, its shadows a little blue.
/// let crypt = PostProcess {
///     temperature_k: Some(9000.0),
///     saturation: Some(0.7),
///     lift_color: Some(Color::new(0.95, 1.0, 1.1)),
///     ..PostProcess::default()
/// };
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PostProcess {
    /// Exposure value at ISO 100 ([`Exposure::ev100`]): each step up halves the brightness shown. Blended in
    /// steps, so that a fade from 0 to 4 passes 2 halfway.
    pub exposure_ev100: Option<f32>,
    /// The share of each pixel's light the bloom spreads around it, from 0 to 1 ([`Bloom`]'s look; its reach
    /// stays the game's).
    pub bloom_intensity: Option<f32>,
    /// How much of a reflection of the screen is laid where one was found, from 0 to 1
    /// ([`Reflections`]' look; its reach stays the game's): at 0.5, half of it and half of the ambient light's
    /// reflection; at 0, the ambient light's alone. Others are brought within.
    pub reflection_intensity: Option<f32>,
    /// The roughness the reflections of the screen fade out at, from 0 to
    /// [`MAX_REFLECTION_ROUGHNESS`](Self::MAX_REFLECTION_ROUGHNESS): rougher surfaces reflect the ambient light
    /// alone, and the fade starts [`Reflections::FADE_SPAN`] under it. Higher, rougher metal reflects what stands
    /// around it, and more of the screen casts rays. Others are brought within.
    pub reflection_max_roughness: Option<f32>,
    /// The white balance: the color temperature, in kelvins, of the light the picture is taken as lit by, made
    /// white. Blender's *Color Balance* in *White Point* mode, its input *Temperature*: below 6,500 K (a warmer
    /// light) the picture turns colder, above it warmer. From 1,800 K to 100,000 K.
    pub temperature_k: Option<f32>,
    /// The white balance's tint: Blender's input *Tint*, 10 for daylight; above, the light is taken as greener and
    /// the picture turns more magenta, below, greener. From −150 to 150.
    pub tint: Option<f32>,
    /// The lift's base value: Blender's *Lift* (in *Lift/Gamma/Gain* mode), which raises the darks most; the lift
    /// is the base plus the [color](Self::lift_color), 1 for none.
    pub lift_base: Option<f32>,
    /// The lift's color, linear: Blender's *Lift* color, white for none.
    pub lift_color: Option<Color>,
    /// The gamma's base value: Blender's *Gamma*, which brightens the middle tones above 1; the gamma is the base
    /// times the [color](Self::gamma_color).
    pub gamma_base: Option<f32>,
    /// The gamma's color, linear: Blender's *Gamma* color, white for none.
    pub gamma_color: Option<Color>,
    /// The gain's base value: Blender's *Gain*, which scales the brights most; the gain is the base times the
    /// [color](Self::gain_color).
    pub gain_base: Option<f32>,
    /// The gain's color, linear: Blender's *Gain* color, white for none.
    pub gain_color: Option<Color>,
    /// How colorful the picture is: 0 grey, 1 as lit, above 1 more colorful. Blender's *RGB to BW* mixed with the
    /// picture by this factor.
    pub saturation: Option<f32>,
    /// How dark the corners grow, as through a real lens: 0 none, 0.3 a third darker in the corners, the light
    /// falling off evenly from the center, round whatever the screen's shape. Below 1.
    pub vignette: Option<f32>,
    /// How strong the film grain is: noise changing each frame over the picture, monochrome, strongest in the
    /// middle tones, none on black and white; at most this much of the encoded brightness each way. A few
    /// hundredths.
    pub film_grain: Option<f32>,
}

impl Component for PostProcess {}

impl PostProcess {
    /// The white balance's temperatures, in kelvins, as Blender's node takes them: from a candle's to a blue sky's.
    /// Others are brought within.
    pub const TEMPERATURE_RANGE_K: (f32, f32) = (1800.0, 100_000.0);
    /// The white balance's tints, as Blender's node takes them. Others are brought within.
    pub const TINT_RANGE: (f32, f32) = (-150.0, 150.0);
    /// The strongest vignette: the corners keep a hundredth of their light. At 1, they would keep none, which no
    /// lens does. Stronger ones are brought to it.
    pub const MAX_VIGNETTE: f32 = 0.99;
    /// The highest [`reflection_max_roughness`](Self::reflection_max_roughness): every surface reflects the screen.
    pub const MAX_REFLECTION_ROUGHNESS: f32 = 1.0;

    /// A look naming only its exposure, at `ev100` ([`exposure_ev100`](Self::exposure_ev100)): a scene's global
    /// volume where the defaults suit the rest.
    #[must_use]
    pub fn with_exposure(ev100: f32) -> Self {
        Self {
            exposure_ev100: Some(ev100),
            ..Self::default()
        }
    }
}

/// The frame's post-processing, every field resolved: the engine's defaults, moved by each volume carrying a
/// [`PostProcess`] by its weight at the reference point. A resource the renderer reads, written each frame by
/// the presentation's `render.post_process` system: games set the look through volumes, never here.
///
/// The fields are [`PostProcess`]'s; the defaults change nothing in the picture but the bloom's
/// ([`Bloom::DEFAULT_INTENSITY`]), the reflections' ([`Reflections::DEFAULT_INTENSITY`] and
/// [`Reflections::DEFAULT_MAX_ROUGHNESS`]) and the exposure (0 EV).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FramePostProcess {
    /// [`PostProcess::exposure_ev100`].
    pub exposure_ev100: f32,
    /// [`PostProcess::bloom_intensity`].
    pub bloom_intensity: f32,
    /// [`PostProcess::reflection_intensity`].
    pub reflection_intensity: f32,
    /// [`PostProcess::reflection_max_roughness`].
    pub reflection_max_roughness: f32,
    /// [`PostProcess::temperature_k`].
    pub temperature_k: f32,
    /// [`PostProcess::tint`].
    pub tint: f32,
    /// [`PostProcess::lift_base`].
    pub lift_base: f32,
    /// [`PostProcess::lift_color`].
    pub lift_color: Color,
    /// [`PostProcess::gamma_base`].
    pub gamma_base: f32,
    /// [`PostProcess::gamma_color`].
    pub gamma_color: Color,
    /// [`PostProcess::gain_base`].
    pub gain_base: f32,
    /// [`PostProcess::gain_color`].
    pub gain_color: Color,
    /// [`PostProcess::saturation`].
    pub saturation: f32,
    /// [`PostProcess::vignette`].
    pub vignette: f32,
    /// [`PostProcess::film_grain`].
    pub film_grain: f32,
}

impl Resource for FramePostProcess {}

impl FramePostProcess {
    /// The engine's defaults: the default [`Exposure`], bloom and reflections, and grading that changes nothing.
    pub const DEFAULT: Self = Self {
        exposure_ev100: Exposure::DEFAULT.ev100,
        bloom_intensity: Bloom::DEFAULT_INTENSITY,
        reflection_intensity: Reflections::DEFAULT_INTENSITY,
        reflection_max_roughness: Reflections::DEFAULT_MAX_ROUGHNESS,
        temperature_k: NEUTRAL_TEMPERATURE_K,
        tint: NEUTRAL_TINT,
        lift_base: 0.0,
        lift_color: Color::WHITE,
        gamma_base: 1.0,
        gamma_color: Color::WHITE,
        gain_base: 1.0,
        gain_color: Color::WHITE,
        saturation: 1.0,
        vignette: 0.0,
        film_grain: 0.0,
    };

    /// The frame's exposure.
    #[must_use]
    pub fn exposure(&self) -> Exposure {
        Exposure {
            ev100: self.exposure_ev100,
        }
    }
}

impl Default for FramePostProcess {
    /// [`DEFAULT`](Self::DEFAULT).
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl From<FramePostProcess> for PostProcess {
    /// A look naming every field, at `frame`'s values: from [`FramePostProcess::DEFAULT`], what each field starts
    /// from when the editor's inspector names it, changing nothing until moved.
    fn from(frame: FramePostProcess) -> Self {
        Self {
            exposure_ev100: Some(frame.exposure_ev100),
            bloom_intensity: Some(frame.bloom_intensity),
            reflection_intensity: Some(frame.reflection_intensity),
            reflection_max_roughness: Some(frame.reflection_max_roughness),
            temperature_k: Some(frame.temperature_k),
            tint: Some(frame.tint),
            lift_base: Some(frame.lift_base),
            lift_color: Some(frame.lift_color),
            gamma_base: Some(frame.gamma_base),
            gamma_color: Some(frame.gamma_color),
            gain_base: Some(frame.gain_base),
            gain_color: Some(frame.gain_color),
            saturation: Some(frame.saturation),
            vignette: Some(frame.vignette),
            film_grain: Some(frame.film_grain),
        }
    }
}

impl VolumeEffect for PostProcess {
    type Blended = FramePostProcess;

    fn blend_into(&self, blended: &mut FramePostProcess, weight: f32) {
        mix_field(&mut blended.exposure_ev100, self.exposure_ev100, weight);
        mix_field(&mut blended.bloom_intensity, self.bloom_intensity, weight);
        mix_field(
            &mut blended.reflection_intensity,
            self.reflection_intensity,
            weight,
        );
        mix_field(
            &mut blended.reflection_max_roughness,
            self.reflection_max_roughness,
            weight,
        );
        mix_field(&mut blended.temperature_k, self.temperature_k, weight);
        mix_field(&mut blended.tint, self.tint, weight);
        mix_field(&mut blended.lift_base, self.lift_base, weight);
        mix_field(&mut blended.lift_color, self.lift_color, weight);
        mix_field(&mut blended.gamma_base, self.gamma_base, weight);
        mix_field(&mut blended.gamma_color, self.gamma_color, weight);
        mix_field(&mut blended.gain_base, self.gain_base, weight);
        mix_field(&mut blended.gain_color, self.gain_color, weight);
        mix_field(&mut blended.saturation, self.saturation, weight);
        mix_field(&mut blended.vignette, self.vignette, weight);
        mix_field(&mut blended.film_grain, self.film_grain, weight);
    }
}

/// The `render.post_process` system: blends the volumes' [`PostProcess`] at the reference point, as the volumes'
/// weights of the frame say, into the [`FramePostProcess`] resource; the defaults without weights.
pub(crate) fn blend_post_process(world: &mut World) {
    let blended = world
        .resource::<VolumeWeights>()
        .map_or_else(FramePostProcess::default, |weights| {
            weights.blend::<PostProcess>(world)
        });
    if let Some(frame) = world.resource_mut::<FramePostProcess>() {
        *frame = blended;
    } else {
        world.insert_resource(blended);
    }
}

#[cfg(test)]
mod tests {
    use fresnel_app::Position;
    use fresnel_core::math::Vec3;
    use fresnel_volumes::{Volume, VolumeShape};

    use super::*;
    use crate::camera::{Camera, CameraAngle};
    use crate::test_support::{HALF_TICK, app, frame, jobs};

    /// A global volume carrying `look`.
    fn global(world: &mut World, priority: i32, look: PostProcess) {
        world.spawn((
            Volume {
                priority,
                ..Volume::new(VolumeShape::Everywhere)
            },
            look,
        ));
    }

    #[test]
    fn without_volumes_the_frame_keeps_the_defaults() {
        let mut world = World::new();
        blend_post_process(&mut world);
        assert_eq!(
            world.resource::<FramePostProcess>(),
            Some(&FramePostProcess::DEFAULT)
        );
    }

    #[test]
    fn the_frame_blends_the_volumes_at_the_camera_s_target() {
        let jobs = jobs();
        let mut app = app(CameraAngle::ISOMETRIC);
        let world = app.world_mut();
        global(
            world,
            0,
            PostProcess {
                exposure_ev100: Some(2.0),
                saturation: Some(0.5),
                ..PostProcess::default()
            },
        );
        // A warm room whose margin the camera's target stands halfway across.
        world.spawn((
            Position::new(Vec3::new(10.0, 0.0, 0.0)),
            Volume {
                margin_m: 2.0,
                priority: 1,
                ..Volume::new(VolumeShape::Sphere { radius_m: 1.0 })
            },
            PostProcess {
                exposure_ev100: Some(4.0),
                lift_color: Some(Color::new(1.0, 0.0, 0.5)),
                reflection_intensity: Some(0.5),
                ..PostProcess::default()
            },
        ));
        world.insert_resource(Camera {
            target: Vec3::new(8.0, 0.0, 0.0),
            ..Camera::default()
        });
        frame(&mut app, HALF_TICK, &jobs);
        let blended = app
            .world()
            .resource::<FramePostProcess>()
            .copied()
            .expect("blended each frame");
        assert_eq!(
            blended,
            FramePostProcess {
                exposure_ev100: 3.0,
                saturation: 0.5,
                lift_color: Color::new(1.0, 0.5, 0.75),
                reflection_intensity: 0.75,
                ..FramePostProcess::DEFAULT
            }
        );
    }
}
