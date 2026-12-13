//! The point volumes are weighed at.

use fresnel_app::drawn_position;
use fresnel_core::math::Vec3;
use fresnel_ecs::{Entity, Resource, World};

/// The point volumes are weighed at, each frame, a resource a game sets: where the player's eye is, so that the
/// mood changes as the player looks or goes there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VolumeReference {
    /// The camera's target, the point the view centers on: panning towards a crypt shows its mood before the
    /// ball is sent there. Not the camera's eye, which stands far back along the view.
    #[default]
    CameraTarget,
    /// An entity, such as the player's character, where it is drawn this frame; the camera's target again while
    /// it is gone or has no `Position`.
    Entity(Entity),
}

impl Resource for VolumeReference {}

impl VolumeReference {
    /// The point in `world`, the camera looking at `camera_target`, in meters.
    #[must_use]
    pub fn point(self, world: &World, camera_target: Vec3) -> Vec3 {
        match self {
            Self::CameraTarget => camera_target,
            Self::Entity(entity) => drawn_position(world, entity).unwrap_or(camera_target),
        }
    }
}

#[cfg(test)]
mod tests {
    use fresnel_app::Position;

    use super::*;

    #[test]
    fn an_entity_is_the_reference_while_it_has_a_position() {
        let mut world = World::new();
        let target = Vec3::new(1.0, 2.0, 0.0);
        let player = world.spawn((Position::new(Vec3::new(5.0, 0.0, 0.0)),));
        assert_eq!(VolumeReference::CameraTarget.point(&world, target), target);
        assert_eq!(
            VolumeReference::Entity(player).point(&world, target),
            Vec3::new(5.0, 0.0, 0.0)
        );
        world.despawn(player).expect("spawned above");
        assert_eq!(
            VolumeReference::Entity(player).point(&world, target),
            target
        );
    }
}
