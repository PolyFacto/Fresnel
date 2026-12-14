//! Height fog by place (ADR 0080): what volumes carry to lay a mist in the world, thick in a pit and none in a
//! clearing. Unlike post-processing, fog is blended where each fogged point lies, on the GPU (`gpu_fog.rs`): the
//! presentation gathers the volumes carrying it each frame, in the order they apply.

use fresnel_app::{FrameTime, Position};
use fresnel_core::math::Vec3;
use fresnel_ecs::{Component, Entity, Query, Res, ResMut, Resource};
use fresnel_volumes::{Volume, VolumeEffect, mix_field};
use serde::{Deserialize, Serialize};

use crate::camera::CameraView;
use crate::color::Color;

/// The mist a volume lays where it stands (ADR 0080): denser below a height, thinner above it, exponentially, so
/// that what lies low sinks into it. A component, next to a [`Volume`] on the same entity.
///
/// **Each field is optional**: a volume changes only what it names, from the engine's defaults
/// ([`BlendedFog::default`]: no fog) or from the volumes applying before it, blended at each point of the world by
/// each volume's weight there. A pit's mist shows at its bottom seen from the clearing next to it; a global volume
/// (`VolumeShape::Everywhere`) sets the mist everywhere else.
///
/// The density at a height `z` is `density × exp(−(z − height_m) / falloff_m)`, per meter. The camera being
/// orthographic, the mist veiling a surface depends on its height and the camera's elevation only, never on how
/// far the camera stands: there is no fog with distance. The mist is lit by the ambient light; where nothing was
/// drawn, the `ClearColor` shows, unfogged.
///
/// **Noise breaks it up** (still, never animated): its height rises and sinks over the ground by up to
/// [`height_variation_m`](Self::height_variation_m), and its density grows and thins by up to
/// [`density_variation`](Self::density_variation) of itself, in swirls of [`swirl_size_m`](Self::swirl_size_m). Both
/// variations are 0 by default: an even mist.
///
/// Scene files write the named fields only: `Fog: (density: 0.4, height_m: 0.3, falloff_m: 0.8)`.
///
/// ```
/// use fresnel_app::Position;
/// use fresnel_core::math::Vec3;
/// use fresnel_ecs::World;
/// use fresnel_render::{Color, Fog};
/// use fresnel_volumes::{Volume, VolumeShape};
///
/// let mut world = World::new();
/// // A crypt's mist, lying under 30 cm, fading in over a meter around the crypt.
/// world.spawn((
///     Position::new(Vec3::new(15.0, 6.0, 1.5)),
///     Volume {
///         margin_m: 1.0,
///         ..Volume::new(VolumeShape::Box { size_m: Vec3::new(6.0, 4.0, 3.0), heading: 0.5 })
///     },
///     Fog {
///         density: Some(0.4),
///         height_m: Some(0.3),
///         falloff_m: Some(0.8),
///         color: Some(Color::new(0.8, 0.85, 0.9)),
///         // Its surface rising and sinking by up to 20 cm, its density by half, in swirls of 1.5 m.
///         height_variation_m: Some(0.2),
///         density_variation: Some(0.5),
///         swirl_size_m: Some(1.5),
///     },
/// ));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Fog {
    /// How much light a meter of mist takes out at [`height_m`](Self::height_m), per meter: 0.1 lets 90 % through
    /// a meter of it. 0 is no mist.
    pub density: Option<f32>,
    /// The height the density is given at, in meters, in the world (not above the volume's position).
    pub height_m: Option<f32>,
    /// Meters over which the density grows by e (2.7 times) below [`height_m`](Self::height_m), and falls by as
    /// much above it: low for mist lying flat, high for a haze thinning slowly upwards. Above 0.
    pub falloff_m: Option<f32>,
    /// The mist's color, linear: the share of each color of the light it takes out that it scatters back (its
    /// albedo, Blender's *Principled Volume*'s *Color*); white for water droplets.
    pub color: Option<Color>,
    /// How far the mist's [`height_m`](Self::height_m) rises and sinks over the ground, by a noise, in meters: its
    /// surface rolls instead of lying flat. 0 is a flat surface.
    pub height_variation_m: Option<f32>,
    /// How much the mist's [`density`](Self::density) grows and thins, by a noise in 3D, as a share of it: 0.5
    /// makes it from half as dense to half as dense again, 1 from clear patches to twice as dense. 0 is an even
    /// mist.
    pub density_variation: Option<f32>,
    /// The size of the noise's swirls, in meters: its largest patches, with others half and a quarter as large
    /// through them. Blended across a margin, the swirls change size without being stretched (ADR 0082). Above 0.
    pub swirl_size_m: Option<f32>,
}

impl Component for Fog {}

/// The fog at a point, every field resolved: the engine's defaults (no fog, white), moved by each volume carrying
/// a [`Fog`] by its weight there. The GPU blends it at each fogged point; [`VolumeWeights::blend`] gives it at the
/// reference point.
///
/// [`VolumeWeights::blend`]: fresnel_volumes::VolumeWeights::blend
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlendedFog {
    /// [`Fog::density`].
    pub density: f32,
    /// [`Fog::height_m`].
    pub height_m: f32,
    /// [`Fog::falloff_m`].
    pub falloff_m: f32,
    /// [`Fog::color`].
    pub color: Color,
    /// [`Fog::height_variation_m`].
    pub height_variation_m: f32,
    /// [`Fog::density_variation`].
    pub density_variation: f32,
    /// [`Fog::swirl_size_m`].
    pub swirl_size_m: f32,
}

impl BlendedFog {
    /// The engine's defaults: no mist (a density of 0), at the ground, thinning over a meter, white, even, in
    /// swirls of 2 m once it varies.
    pub const DEFAULT: Self = Self {
        density: 0.0,
        height_m: 0.0,
        falloff_m: 1.0,
        color: Color::WHITE,
        height_variation_m: 0.0,
        density_variation: 0.0,
        swirl_size_m: 2.0,
    };
}

impl Default for BlendedFog {
    /// [`DEFAULT`](Self::DEFAULT).
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl From<BlendedFog> for Fog {
    /// A fog naming every field, at `blended`'s values: from [`BlendedFog::DEFAULT`], what each field starts from
    /// when the editor's inspector names it, changing nothing until moved.
    fn from(blended: BlendedFog) -> Self {
        Self {
            density: Some(blended.density),
            height_m: Some(blended.height_m),
            falloff_m: Some(blended.falloff_m),
            color: Some(blended.color),
            height_variation_m: Some(blended.height_variation_m),
            density_variation: Some(blended.density_variation),
            swirl_size_m: Some(blended.swirl_size_m),
        }
    }
}

impl VolumeEffect for Fog {
    type Blended = BlendedFog;

    fn blend_into(&self, blended: &mut BlendedFog, weight: f32) {
        mix_field(&mut blended.density, self.density, weight);
        mix_field(&mut blended.height_m, self.height_m, weight);
        mix_field(&mut blended.falloff_m, self.falloff_m, weight);
        mix_field(&mut blended.color, self.color, weight);
        mix_field(
            &mut blended.height_variation_m,
            self.height_variation_m,
            weight,
        );
        mix_field(
            &mut blended.density_variation,
            self.density_variation,
            weight,
        );
        mix_field(&mut blended.swirl_size_m, self.swirl_size_m, weight);
    }
}

/// A volume carrying a [`Fog`], where the frame draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FogVolume {
    pub(crate) entity: Entity,
    pub(crate) volume: Volume,
    pub(crate) fog: Fog,
    /// Its interpolated position; `None` for a global volume without one.
    pub(crate) position: Option<Vec3>,
}

impl FogVolume {
    /// Whether some of it may show through `camera`: a global volume always, a shaped one without a position never.
    pub(crate) fn may_show(&self, camera: &CameraView) -> bool {
        let reach = self.volume.shape.bounding_radius() + self.volume.margin_m.max(0.0);
        reach.is_infinite()
            || self
                .position
                .is_some_and(|position| camera.may_show_sphere(position, reach))
    }
}

/// Every volume carrying a [`Fog`] the frame draws, in the order they apply (by priority, the lowest first, then
/// by entity), a resource the presentation's `render.fog` fills each frame, its storage reused.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct FogVolumes {
    volumes: Vec<FogVolume>,
}

impl Resource for FogVolumes {}

impl FogVolumes {
    /// Replaces the volumes with `volumes`, put in the order they apply. Allocates nothing once its storage holds as
    /// many.
    fn gather(&mut self, volumes: impl IntoIterator<Item = FogVolume>) {
        self.volumes.clear();
        self.volumes.extend(volumes);
        self.volumes
            .sort_unstable_by_key(|fog| (fog.volume.priority, fog.entity));
    }

    /// The volumes, in the order they apply.
    pub(crate) fn as_slice(&self) -> &[FogVolume] {
        &self.volumes
    }
}

/// The presentation system `render.fog`: fills the [`FogVolumes`] with the world's volumes carrying a [`Fog`], at
/// their interpolated position.
pub(crate) fn prepare_fog(
    volumes: Query<(Entity, &Volume, &Fog, Option<&Position>)>,
    time: Res<FrameTime>,
    mut list: ResMut<FogVolumes>,
) {
    let interpolation = time.interpolation();
    list.gather(
        volumes
            .iter()
            .map(|(entity, volume, fog, position)| FogVolume {
                entity,
                volume: *volume,
                fog: *fog,
                position: position.map(|position| position.interpolated(interpolation)),
            }),
    );
}

#[cfg(test)]
mod tests {
    use fresnel_volumes::VolumeShape;

    use super::*;
    use crate::camera::{Camera, CameraAngle};
    use crate::test_support::{HALF_TICK, app, frame, jobs};

    #[test]
    fn the_presentation_gathers_the_fog_volumes_in_the_order_they_apply() {
        let jobs = jobs();
        let mut app = app(CameraAngle::ISOMETRIC);
        let world = app.world_mut();
        let pit = world.spawn((
            Position::new(Vec3::new(2.0, 0.0, 0.0)),
            Volume {
                priority: 3,
                ..Volume::new(VolumeShape::Sphere { radius_m: 1.0 })
            },
            Fog {
                density: Some(0.5),
                ..Fog::default()
            },
        ));
        let haze = world.spawn((
            Volume::new(VolumeShape::Everywhere),
            Fog {
                density: Some(0.01),
                ..Fog::default()
            },
        ));
        // A volume carrying no fog is not gathered.
        world.spawn((Volume::new(VolumeShape::Everywhere),));
        world.get_mut::<Position>(pit).expect("alive").current = Vec3::new(4.0, 0.0, 0.0);
        frame(&mut app, HALF_TICK, &jobs);
        let volumes = app
            .world()
            .resource::<FogVolumes>()
            .expect("added with the systems")
            .as_slice();
        let gathered: Vec<_> = volumes
            .iter()
            .map(|fog| (fog.entity, fog.position))
            .collect();
        assert_eq!(
            gathered,
            [(haze, None), (pit, Some(Vec3::new(3.0, 0.0, 0.0)))],
            "the pit drawn halfway between two ticks"
        );
    }

    #[test]
    fn a_fog_volume_may_show_if_its_margin_reaches_the_view() {
        let entity = fresnel_ecs::World::new().spawn(());
        let camera = Camera {
            target: Vec3::ZERO,
            ..Camera::default()
        }
        .view(fresnel_core::math::UVec2::new(1280, 720));
        let volume = |x: f32, margin_m: f32| FogVolume {
            entity,
            volume: Volume {
                margin_m,
                ..Volume::new(VolumeShape::Sphere { radius_m: 1.0 })
            },
            fog: Fog::default(),
            position: Some(Vec3::new(x, -x, 0.0)),
        };
        assert!(volume(0.0, 0.0).may_show(&camera));
        let far = 100.0;
        assert!(!volume(far, 0.0).may_show(&camera));
        assert!(volume(far, far * 2.0).may_show(&camera), "its margin");
        let global = FogVolume {
            volume: Volume::new(VolumeShape::Everywhere),
            position: None,
            ..volume(far, 0.0)
        };
        assert!(global.may_show(&camera));
        let lost = FogVolume {
            position: None,
            ..volume(0.0, 0.0)
        };
        assert!(!lost.may_show(&camera), "a shape needs a place");
    }

    #[test]
    fn the_fog_blends_each_named_field_from_the_defaults() {
        let fog = Fog {
            density: Some(0.4),
            color: Some(Color::new(0.0, 0.5, 1.0)),
            density_variation: Some(0.6),
            swirl_size_m: Some(4.0),
            ..Fog::default()
        };
        let mut blended = BlendedFog::default();
        fog.blend_into(&mut blended, 0.5);
        assert_eq!(
            blended,
            BlendedFog {
                density: 0.2,
                color: Color::new(0.5, 0.75, 1.0),
                density_variation: 0.3,
                swirl_size_m: 3.0,
                ..BlendedFog::DEFAULT
            }
        );
    }
}
