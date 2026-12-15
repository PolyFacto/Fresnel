//! The ambient light, by place (ADR 0043, ADR 0084): the light coming from all around, the scene's and what volumes
//! make of it where they stand. As the fog, it is blended where each lit point lies, on the GPU (`gpu_ambient.rs`):
//! the presentation gathers the scene's light and the volumes carrying one each frame, in the order they apply
//! (`placed_volume.rs`).

use std::f32::consts::PI;
use std::time::Duration;

use fresnel_app::{FrameTime, Position};
use fresnel_core::log::Level;
use fresnel_core::log_every;
use fresnel_ecs::{Component, Entity, Query, Res, ResMut};
use fresnel_volumes::{Volume, VolumeEffect, VolumeShape, mix_field};
use serde::{Deserialize, Serialize};

use crate::color::Color;
use crate::exposure::Exposure;
use crate::placed_volume::{PlacedVolume, PlacedVolumes};

/// Interval between two warnings about the scene's ambient lights, which may repeat every frame.
const REPORT_INTERVAL: Duration = Duration::from_secs(5);

/// The volume the scene's ambient light applies as: everywhere. It applies before every volume, whatever their
/// priorities.
const SCENE_VOLUME: Volume = Volume {
    shape: VolumeShape::Everywhere,
    margin_m: 0.0,
    priority: 0,
};

/// The light coming from all around: the sky above, the ground below. It lights every surface, darkened where
/// the sprites' ambient occlusion says little of the surroundings is seen (inside a flute, under a barrel).
///
/// A surface facing up receives the sky's light, a surface facing down the ground's, one facing sideways half of
/// each. Polished surfaces reflect it too, where the screen-space reflections found nothing to show
/// ([`Reflections`](crate::Reflections)), so that metal never goes black; the mist of the [`Fog`](crate::Fog)
/// volumes scatters it.
///
/// **It is a thing of the place** (ADR 0084). On an entity without a `Volume`, it is the scene's: the light of
/// everywhere a volume says nothing (the renderer uses one). Next to a `Volume` on the same entity, it is that
/// place's: a crypt is lit by its own darkness and its metal reflects it, a courtyard by the sky, and crossing the
/// volume's margin changes both smoothly, each point of the world lit by the light of where it stands.
///
/// **Each field is optional**: a light changes only what it names, from the engine's defaults
/// ([`BlendedAmbientLight::default`]: the [neutral](Self::neutral) light, under which a world without lights looks
/// as the sprites were drawn), from the scene's light, or from the volumes applying before it. A volume naming the
/// illuminance alone dims the scene's sky and ground where it stands.
///
/// Scene files write the named fields only: `AmbientLight: (sky: (red: 0.3, green: 0.4, blue: 0.6),
/// illuminance_lux: 2.0)`.
///
/// ```
/// use fresnel_app::Position;
/// use fresnel_core::math::Vec3;
/// use fresnel_ecs::World;
/// use fresnel_render::{AmbientLight, Color};
/// use fresnel_volumes::{Volume, VolumeShape};
///
/// let mut world = World::new();
/// // The scene's: dusk, a blue sky over warm ground.
/// world.spawn((AmbientLight::new(Color::new(0.6, 0.7, 1.0), Color::new(0.35, 0.3, 0.25), 20.0),));
/// // A crypt's: twenty times darker, under the same colors, fading in over a meter around it.
/// world.spawn((
///     Position::new(Vec3::new(15.0, 6.0, 1.5)),
///     Volume {
///         margin_m: 1.0,
///         ..Volume::new(VolumeShape::Box { size_m: Vec3::new(6.0, 4.0, 3.0), heading: 0.5 })
///     },
///     AmbientLight { illuminance_lux: Some(1.0), ..AmbientLight::default() },
/// ));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AmbientLight {
    /// The sky's color, linear.
    pub sky: Option<Color>,
    /// The ground's color, linear: the sky's light bounced back.
    pub ground: Option<Color>,
    /// Illuminance of a surface facing up, under a white sky, in lux: about 10,000 under an overcast day,
    /// 1 at dusk, 0.01 on a moonless night.
    pub illuminance_lux: Option<f32>,
}

impl Component for AmbientLight {}

impl AmbientLight {
    /// A light naming every field: a sky of `sky` over a ground of `ground`, giving `illuminance_lux` to a surface
    /// facing up under a white sky.
    #[must_use]
    pub const fn new(sky: Color, ground: Color, illuminance_lux: f32) -> Self {
        Self {
            sky: Some(sky),
            ground: Some(ground),
            illuminance_lux: Some(illuminance_lux),
        }
    }

    /// [`BlendedAmbientLight::neutral`] at `exposure`, every field named.
    #[must_use]
    pub fn neutral(exposure: Exposure) -> Self {
        BlendedAmbientLight::neutral(exposure).into()
    }
}

/// The ambient light at a point, every field resolved: the engine's defaults (the [neutral](Self::neutral) light at
/// the default [`Exposure`]), moved by the scene's [`AmbientLight`], then by each volume carrying one by its weight
/// there. The GPU blends it at each lit point; [`ambient_light_at`] gives it at any point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlendedAmbientLight {
    /// [`AmbientLight::sky`].
    pub sky: Color,
    /// [`AmbientLight::ground`].
    pub ground: Color,
    /// [`AmbientLight::illuminance_lux`].
    pub illuminance_lux: f32,
}

impl BlendedAmbientLight {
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

impl Default for BlendedAmbientLight {
    /// The [neutral](Self::neutral) light at the default [`Exposure`]: a world without lights looks as the sprites
    /// were drawn.
    fn default() -> Self {
        Self::neutral(Exposure::default())
    }
}

impl From<BlendedAmbientLight> for AmbientLight {
    /// A light naming every field, at `blended`'s values: from the defaults, what each field starts from when the
    /// editor's inspector names it, changing nothing until moved.
    fn from(blended: BlendedAmbientLight) -> Self {
        Self::new(blended.sky, blended.ground, blended.illuminance_lux)
    }
}

impl VolumeEffect for AmbientLight {
    type Blended = BlendedAmbientLight;

    fn blend_into(&self, blended: &mut BlendedAmbientLight, weight: f32) {
        mix_field(&mut blended.sky, self.sky, weight);
        mix_field(&mut blended.ground, self.ground, weight);
        mix_field(&mut blended.illuminance_lux, self.illuminance_lux, weight);
    }
}

/// The scene's ambient light and every volume carrying one the frame draws, in the order they apply, a resource the
/// presentation's `render.ambient` fills each frame.
pub(crate) type AmbientVolumes = PlacedVolumes<AmbientLight>;

/// The presentation system `render.ambient`: fills the [`AmbientVolumes`] with the scene's [`AmbientLight`] (that of
/// an entity without a [`Volume`]; of several, that of the entity of the smallest index, so that the choice does not
/// change from frame to frame while they stay, the others reported) and the world's volumes carrying one, at their
/// interpolated position.
pub(crate) fn prepare_ambient(
    lights: Query<(Entity, &AmbientLight, Option<&Volume>, Option<&Position>)>,
    time: Res<FrameTime>,
    mut list: ResMut<AmbientVolumes>,
) {
    let interpolation = time.interpolation();
    let mut scene: Option<PlacedVolume<AmbientLight>> = None;
    let mut scene_lights = 0_usize;
    for (entity, light, volume, position) in lights.iter() {
        if volume.is_some() {
            continue;
        }
        scene_lights += 1;
        if scene.is_none_or(|first| entity.index() < first.entity.index()) {
            scene = Some(PlacedVolume {
                entity,
                volume: SCENE_VOLUME,
                carried: *light,
                position: position.map(|position| position.interpolated(interpolation)),
            });
        }
    }
    if scene_lights > 1 {
        log_every!(
            REPORT_INTERVAL,
            Level::Warn,
            "{scene_lights} ambient lights without a volume in the world: only one is used"
        );
    }
    let volumes = lights
        .iter()
        .filter_map(|(entity, light, volume, position)| {
            Some(PlacedVolume {
                entity,
                volume: *volume?,
                carried: *light,
                position: position.map(|position| position.interpolated(interpolation)),
            })
        });
    list.gather_over(scene, volumes);
}

#[cfg(test)]
mod tests {
    use fresnel_app::App;
    use fresnel_core::math::Vec3;
    use fresnel_ecs::World;

    use super::*;
    use crate::camera::CameraAngle;
    use crate::test_support::{HALF_TICK, app, frame, jobs};

    /// Largest rounding error accepted on illuminances.
    const TOLERANCE: f32 = 1e-5;

    /// A light naming its illuminance alone.
    fn lux(illuminance_lux: f32) -> AmbientLight {
        AmbientLight {
            illuminance_lux: Some(illuminance_lux),
            ..AmbientLight::default()
        }
    }

    /// The ambient light of `world` at `point`, as the last frame drawn lit it.
    fn ambient_light_at(world: &World, point: Vec3) -> BlendedAmbientLight {
        world
            .resource::<AmbientVolumes>()
            .map(|volumes| volumes.blended_at(point))
            .unwrap_or_default()
    }

    /// Runs a frame of `app`; returns the ambient light it lights `point` by.
    fn light_at(app: &mut App, point: Vec3) -> BlendedAmbientLight {
        frame(app, HALF_TICK, &jobs());
        ambient_light_at(app.world(), point)
    }

    #[test]
    fn the_neutral_ambient_light_shows_base_colors_as_they_are_at_any_exposure() {
        // A matte white surface facing up reflects E / π candelas per square meter.
        for exposure in [Exposure::default(), Exposure { ev100: 10.0 }] {
            let luminance = BlendedAmbientLight::neutral(exposure).illuminance_lux / PI;
            assert!((luminance * exposure.scale() - 1.0).abs() < TOLERANCE);
        }
        assert_eq!(
            AmbientLight::from(BlendedAmbientLight::default()),
            AmbientLight::neutral(Exposure::default())
        );
    }

    #[test]
    fn a_world_without_ambient_light_is_lit_by_the_neutral_one() {
        let mut app = app(CameraAngle::ISOMETRIC);
        assert_eq!(
            ambient_light_at(app.world(), Vec3::ZERO),
            BlendedAmbientLight::default(),
            "before the first frame"
        );
        assert_eq!(
            light_at(&mut app, Vec3::ZERO),
            BlendedAmbientLight::default()
        );
    }

    #[test]
    fn the_scene_s_light_is_the_first_without_a_volume() {
        let mut app = app(CameraAngle::ISOMETRIC);
        let world = app.world_mut();
        let first = world.spawn((lux(0.01),));
        world.spawn((lux(5.0),));
        let far = Vec3::splat(1000.0);
        assert_eq!(light_at(&mut app, far).illuminance_lux, 0.01);
        app.world_mut().despawn(first).expect("alive");
        let night = light_at(&mut app, far);
        assert_eq!(night.illuminance_lux, 5.0);
        assert_eq!(night.sky, Color::WHITE, "what it does not name");
    }

    #[test]
    fn a_volume_s_light_stands_over_the_scene_s_where_it_weighs() {
        let mut app = app(CameraAngle::ISOMETRIC);
        let world = app.world_mut();
        let sky = Color::new(0.6, 0.7, 1.0);
        let ground = Color::new(0.35, 0.3, 0.25);
        // A volume below every other in priority still applies over the scene's light.
        let crypt = world.spawn((
            Position::new(Vec3::new(2.0, 0.0, 0.0)),
            Volume {
                margin_m: 1.0,
                priority: i32::MIN,
                ..Volume::new(VolumeShape::Sphere { radius_m: 1.0 })
            },
            lux(1.0),
        ));
        world.spawn((AmbientLight::new(sky, ground, 20.0),));
        // A shaped volume without a position weighs nothing.
        world.spawn((
            Volume::new(VolumeShape::Sphere { radius_m: 50.0 }),
            lux(99.0),
        ));
        world.get_mut::<Position>(crypt).expect("alive").current = Vec3::new(4.0, 0.0, 0.0);

        // The crypt is drawn halfway between two ticks: at 3 m.
        frame(&mut app, HALF_TICK, &jobs());
        let light_at = |x: f32| ambient_light_at(app.world(), Vec3::new(x, 0.0, 0.0));
        let inside = light_at(3.0);
        assert_eq!((inside.illuminance_lux, inside.sky), (1.0, sky));
        let halfway = light_at(4.5);
        assert!((halfway.illuminance_lux - 10.5).abs() < TOLERANCE);
        let outside = light_at(-3.0);
        assert_eq!(
            outside,
            BlendedAmbientLight {
                sky,
                ground,
                illuminance_lux: 20.0
            }
        );
    }
}
