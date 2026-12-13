//! The volumes' weights at the reference point, each frame.

use fresnel_core::math::Vec3;
use fresnel_ecs::{Entity, Resource};

use crate::Volume;

/// A volume weighing something at the reference point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VolumeWeight {
    /// The volume's entity.
    pub entity: Entity,
    /// Its [`Volume::priority`].
    pub priority: i32,
    /// How much the reference point stands in it: above 0, at most 1.
    pub weight: f32,
}

/// The volumes weighing something at the reference point ([`VolumeReference`](crate::VolumeReference)), a
/// resource the presentation computes each frame: those of nonzero weight, in the order they apply (by priority,
/// the lowest first, then by entity), contiguous, their storage reused from frame to frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VolumeWeights {
    point: Vec3,
    weights: Vec<VolumeWeight>,
}

impl Resource for VolumeWeights {}

impl VolumeWeights {
    /// No volume weighing anything, at the origin.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Weighs `volumes` at `point`, each a volume's entity, the volume and its position (`None` without one),
    /// replacing the previous weights. Allocates nothing once its storage holds as many volumes as weigh
    /// something.
    pub fn weigh<'a>(
        &mut self,
        point: Vec3,
        volumes: impl IntoIterator<Item = (Entity, &'a Volume, Option<Vec3>)>,
    ) {
        self.point = point;
        self.weights.clear();
        self.weights.extend(
            volumes
                .into_iter()
                .map(|(entity, volume, position)| VolumeWeight {
                    entity,
                    priority: volume.priority,
                    weight: volume.weight(position, point),
                })
                .filter(|weighed| weighed.weight > 0.0),
        );
        self.weights
            .sort_unstable_by_key(|weighed| (weighed.priority, weighed.entity));
    }

    /// The point the volumes were weighed at, in meters.
    #[must_use]
    pub fn point(&self) -> Vec3 {
        self.point
    }

    /// The volumes weighing something, in the order they apply.
    #[must_use]
    pub fn as_slice(&self) -> &[VolumeWeight] {
        &self.weights
    }

    /// The weight of the volume `entity` at the reference point: 0 if it weighs nothing there, or is no volume.
    #[must_use]
    pub fn weight(&self, entity: Entity) -> f32 {
        self.weights
            .iter()
            .find(|weighed| weighed.entity == entity)
            .map_or(0.0, |weighed| weighed.weight)
    }
}

#[cfg(test)]
mod tests {
    use fresnel_ecs::World;

    use super::*;
    use crate::VolumeShape;

    fn volume(shape: VolumeShape, priority: i32) -> Volume {
        Volume {
            priority,
            ..Volume::new(shape)
        }
    }

    #[test]
    fn the_volumes_weighing_something_are_listed_by_priority_then_entity() {
        let mut world = World::new();
        let [first, second, third, far] = [(); 4].map(|()| world.spawn(()));
        let sphere = VolumeShape::Sphere { radius_m: 1.0 };
        let volumes = [
            (third, volume(VolumeShape::Everywhere, -1), None),
            (far, volume(sphere, 0), Some(Vec3::splat(10.0))),
            (second, volume(sphere, 2), Some(Vec3::ZERO)),
            (first, volume(sphere, 2), Some(Vec3::ZERO)),
        ];
        let mut weights = VolumeWeights::new();
        weights.weigh(
            Vec3::X,
            volumes
                .iter()
                .map(|(entity, volume, position)| (*entity, volume, *position)),
        );
        let order: Vec<_> = weights
            .as_slice()
            .iter()
            .map(|weighed| weighed.entity)
            .collect();
        assert_eq!(order, [third, first, second]);
        assert_eq!(weights.point(), Vec3::X);
        assert_eq!(weights.weight(first), 1.0);
        assert_eq!(weights.weight(far), 0.0, "too far");
    }
}
