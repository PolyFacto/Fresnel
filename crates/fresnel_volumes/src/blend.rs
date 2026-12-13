//! Blending what volumes carry: each user's own component, its fields optional.

use fresnel_ecs::{Component, World};

use crate::VolumeWeights;

/// A value volumes blend: moved in a straight line towards another by a weight. Each user blends its fields in
/// the unit they move evenly in (exposure in EV, colors per channel).
pub trait Mix: Copy {
    /// This value moved towards `towards` by `weight`: itself at 0, `towards` exactly at 1.
    #[must_use]
    fn mix(self, towards: Self, weight: f32) -> Self;
}

impl Mix for f32 {
    fn mix(self, towards: Self, weight: f32) -> Self {
        // Not `self + (towards - self) * weight`, which may miss `towards` by a rounding error at a weight of 1.
        towards * weight + self * (1.0 - weight)
    }
}

/// A component volumes carry, whose fields are each optional: a volume changes only the fields it names
/// (`PostProcess`, `Fog`, a reverb). [`VolumeWeights::blend`] blends it at the reference point.
pub trait VolumeEffect: Component {
    /// What the blending gives: every field resolved, starting from the engine's defaults
    /// ([`Default::default`]).
    type Blended: Default;

    /// Moves each field of `blended` this component names towards its value by `weight` ([`mix_field`]).
    fn blend_into(&self, blended: &mut Self::Blended, weight: f32);
}

/// Moves `value` towards `named` by `weight`, if a volume names it; leaves it otherwise.
pub fn mix_field<T: Mix>(value: &mut T, named: Option<T>, weight: f32) {
    if let Some(named) = named {
        *value = value.mix(named, weight);
    }
}

impl VolumeWeights {
    /// The effect `E` at the reference point: each field from its default, moved by each volume weighing
    /// something and carrying `E` towards its value, by its weight, in the order the volumes apply. Global
    /// volumes set the base; a volume of higher priority wins where it weighs 1.
    #[must_use]
    pub fn blend<E: VolumeEffect>(&self, world: &World) -> E::Blended {
        let mut blended = E::Blended::default();
        for weighed in self.as_slice() {
            if let Some(effect) = world.get::<E>(weighed.entity) {
                effect.blend_into(&mut blended, weighed.weight);
            }
        }
        blended
    }
}

#[cfg(test)]
mod tests {
    use fresnel_core::math::Vec3;
    use fresnel_ecs::Entity;

    use super::*;
    use crate::{Volume, VolumeShape};

    /// An effect of two optional fields, as `PostProcess` is.
    #[derive(Clone, Copy, Debug, Default)]
    struct Look {
        exposure: Option<f32>,
        saturation: Option<f32>,
    }

    impl Component for Look {}

    /// The look a [`Look`] blends into: each field resolved, the defaults [`DEFAULT_LOOK`]'s.
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct BlendedLook {
        exposure: f32,
        saturation: f32,
    }

    const DEFAULT_LOOK: BlendedLook = BlendedLook {
        exposure: 0.0,
        saturation: 1.0,
    };

    impl Default for BlendedLook {
        fn default() -> Self {
            DEFAULT_LOOK
        }
    }

    impl VolumeEffect for Look {
        type Blended = BlendedLook;

        fn blend_into(&self, blended: &mut BlendedLook, weight: f32) {
            mix_field(&mut blended.exposure, self.exposure, weight);
            mix_field(&mut blended.saturation, self.saturation, weight);
        }
    }

    /// A sphere of 1 m with a margin of 1 m, at the origin.
    const SPHERE: VolumeShape = VolumeShape::Sphere { radius_m: 1.0 };
    /// Where a [`SPHERE`] weighs a half: halfway across its margin.
    const HALFWAY: Vec3 = Vec3::new(1.5, 0.0, 0.0);

    /// A world of volumes, weighed at a point.
    struct Scene {
        world: World,
    }

    impl Scene {
        fn new() -> Self {
            Self {
                world: World::new(),
            }
        }

        fn add(&mut self, shape: VolumeShape, priority: i32, look: Look) -> Entity {
            self.world.spawn((
                Volume {
                    shape,
                    margin_m: 1.0,
                    priority,
                },
                look,
            ))
        }

        /// The look at `point`, all volumes standing at the origin.
        fn look_at(&mut self, point: Vec3) -> BlendedLook {
            let mut volumes = fresnel_ecs::QueryState::<(Entity, &Volume)>::new(&mut self.world);
            let mut weights = VolumeWeights::new();
            weights.weigh(
                point,
                volumes
                    .iter(&self.world)
                    .map(|(entity, volume)| (entity, volume, Some(Vec3::ZERO))),
            );
            weights.blend::<Look>(&self.world)
        }
    }

    fn exposure(exposure: f32) -> Look {
        Look {
            exposure: Some(exposure),
            ..Look::default()
        }
    }

    #[test]
    fn without_volumes_every_field_keeps_its_default() {
        assert_eq!(Scene::new().look_at(Vec3::ZERO), DEFAULT_LOOK);
    }

    #[test]
    fn a_field_named_by_one_volume_only_leaves_the_others_at_their_default() {
        let mut scene = Scene::new();
        scene.add(SPHERE, 0, exposure(-2.0));
        assert_eq!(
            scene.look_at(Vec3::ZERO),
            BlendedLook {
                exposure: -2.0,
                ..DEFAULT_LOOK
            }
        );
        assert_eq!(
            scene.look_at(HALFWAY).exposure,
            -1.0,
            "halfway across the margin"
        );
    }

    #[test]
    fn the_higher_priority_applies_last_and_wins_where_it_weighs_one() {
        let mut scene = Scene::new();
        // Added first, applied last.
        scene.add(SPHERE, 5, exposure(4.0));
        scene.add(VolumeShape::Everywhere, 0, exposure(-2.0));
        assert_eq!(scene.look_at(Vec3::ZERO).exposure, 4.0);
        assert_eq!(
            scene.look_at(HALFWAY).exposure,
            1.0,
            "the global's, then halfway to 4"
        );
        assert_eq!(scene.look_at(Vec3::splat(5.0)).exposure, -2.0);
    }

    #[test]
    fn equal_priorities_apply_by_entity() {
        let mut scene = Scene::new();
        scene.add(SPHERE, 1, exposure(1.0));
        scene.add(SPHERE, 1, exposure(3.0));
        assert_eq!(
            scene.look_at(Vec3::ZERO).exposure,
            3.0,
            "the later entity wins"
        );
        // Half of 1 from 0, then halfway to 3.
        assert_eq!(scene.look_at(HALFWAY).exposure, 1.75);
    }

    #[test]
    fn a_nested_volume_changes_only_what_it_names() {
        let mut scene = Scene::new();
        // A crypt naming both fields, and a pocket of mist inside it naming one.
        scene.add(
            VolumeShape::Sphere { radius_m: 5.0 },
            1,
            Look {
                exposure: Some(-1.0),
                saturation: Some(0.5),
            },
        );
        scene.add(
            SPHERE,
            2,
            Look {
                saturation: Some(0.0),
                ..Look::default()
            },
        );
        assert_eq!(
            scene.look_at(Vec3::ZERO),
            BlendedLook {
                exposure: -1.0,
                saturation: 0.0
            }
        );
        assert_eq!(
            scene.look_at(Vec3::new(3.0, 0.0, 0.0)),
            BlendedLook {
                exposure: -1.0,
                saturation: 0.5
            }
        );
    }

    #[test]
    fn of_two_global_volumes_the_higher_priority_wins() {
        let mut scene = Scene::new();
        scene.add(VolumeShape::Everywhere, 3, exposure(2.0));
        scene.add(VolumeShape::Everywhere, 0, exposure(-1.0));
        assert_eq!(scene.look_at(Vec3::splat(100.0)).exposure, 2.0);
    }
}
