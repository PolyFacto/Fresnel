//! Volumes in an app: their resources, the scenes' and scripts' knowledge of them, and their weights each frame.

use std::mem;

use fresnel_app::{App, FrameTime, Position};
use fresnel_assets::SceneRegistry;
use fresnel_core::math::Vec3;
use fresnel_ecs::{Entity, QueryState, World};
use fresnel_script::{Presentation, register_component, register_library};

use crate::scripting::VOLUMES_LIBRARY;
use crate::{Volume, VolumeReference, VolumeWeights};

/// The presentation stage weighing the volumes, and its only system.
const WEIGH: &str = "volumes.weigh";

/// The volumes with their entity and position, as the weighing reads them.
type Volumes = QueryState<(Entity, &'static Volume, Option<&'static Position>)>;

/// Adds volumes to `app`; does nothing if it has them already.
///
/// Scene files and scripts learn [`Volume`], and the presentation's scripts get the `volumes` library. A stage of
/// the presentation, `volumes.weigh`, weighs each frame every volume at the [`VolumeReference`] (added as the
/// camera's target if the game set none) into the [`VolumeWeights`] resource. `camera_target` gives the point the
/// camera looks at, which only the renderer knows: `fresnel_render` adds volumes, before its own stage, so that
/// games need not.
pub fn add_volumes(app: &mut App, camera_target: fn(&World) -> Vec3) {
    if app.world().resource::<VolumeWeights>().is_some() {
        return;
    }
    let world = app.world_mut();
    world.insert_resource(VolumeWeights::new());
    if world.resource::<VolumeReference>().is_none() {
        world.insert_resource(VolumeReference::default());
    }
    let mut registry = world.remove_resource::<SceneRegistry>().unwrap_or_default();
    registry.register::<Volume>();
    world.insert_resource(registry);
    register_component::<Volume>(world);
    register_library::<Presentation>(world, &VOLUMES_LIBRARY);
    let mut volumes = Volumes::new(world);
    let mut weighed = VolumeWeights::new();
    let (schedule, _) = app.presentation_mut();
    let stage = schedule.add_stage(WEIGH);
    schedule.add_exclusive_system(stage, WEIGH, move |world, _| {
        let camera_target = camera_target(world);
        weigh_volumes(world, camera_target, &mut volumes, &mut weighed);
    });
}

/// Weighs `volumes` at the reference point of `world`, the camera looking at `camera_target`, into the world's
/// [`VolumeWeights`]. `weighed` holds the weights of the frame before, whose storage is reused, and is swapped with
/// the resource: nothing is allocated once both have grown.
fn weigh_volumes(
    world: &mut World,
    camera_target: Vec3,
    volumes: &mut Volumes,
    weighed: &mut VolumeWeights,
) {
    let reference = world
        .resource::<VolumeReference>()
        .copied()
        .unwrap_or_default();
    let point = reference.point(world, camera_target);
    // Where entities are drawn: between the two last ticks, or where they stand without a frame time.
    let interpolation = world
        .resource::<FrameTime>()
        .map_or(1.0, FrameTime::interpolation);
    weighed.weigh(
        point,
        volumes.iter(world).map(|(entity, volume, position)| {
            (
                entity,
                volume,
                position.map(|position| position.interpolated(interpolation)),
            )
        }),
    );
    if let Some(weights) = world.resource_mut::<VolumeWeights>() {
        mem::swap(weights, weighed);
    }
}

#[cfg(test)]
mod tests {
    use fresnel_app::AppSettings;
    use fresnel_core::allocation_count::allocator_calls;

    use super::*;
    use crate::VolumeShape;

    /// The camera's target in the tests' worlds.
    fn origin(_: &World) -> Vec3 {
        Vec3::ZERO
    }

    fn app() -> App {
        let mut app = App::new(AppSettings::new(1));
        add_volumes(&mut app, origin);
        app
    }

    #[test]
    fn the_presentation_weighs_the_volumes_at_the_reference_point() {
        let mut app = app();
        let world = app.world_mut();
        let near = world.spawn((
            Position::new(Vec3::new(1.5, 0.0, 0.0)),
            Volume::new(VolumeShape::Sphere { radius_m: 2.0 }),
        ));
        let global = world.spawn((Volume::new(VolumeShape::Everywhere),));
        let player = world.spawn((Position::new(Vec3::new(50.0, 0.0, 0.0)),));
        let mut volumes = Volumes::new(world);
        let mut weighed = VolumeWeights::new();
        weigh_volumes(world, Vec3::ZERO, &mut volumes, &mut weighed);
        let weights = world.resource::<VolumeWeights>().expect("added");
        assert_eq!((weights.weight(near), weights.weight(global)), (1.0, 1.0));

        world.insert_resource(VolumeReference::Entity(player));
        weigh_volumes(world, Vec3::ZERO, &mut volumes, &mut weighed);
        let weights = world.resource::<VolumeWeights>().expect("added");
        assert_eq!(weights.point(), Vec3::new(50.0, 0.0, 0.0));
        assert_eq!((weights.weight(near), weights.weight(global)), (0.0, 1.0));
    }

    #[test]
    fn adding_volumes_twice_changes_nothing() {
        let mut app = app();
        add_volumes(&mut app, origin);
        assert!(app.world().resource::<SceneRegistry>().is_some());
    }

    #[test]
    fn weighing_allocates_nothing_once_warm() {
        // The counting allocator is this crate's tests' global allocator (`lib.rs`).
        let mut app = app();
        let world = app.world_mut();
        for index in 0..100_u8 {
            let at = Vec3::new(f32::from(index), 0.0, 0.0);
            world.spawn((
                Position::new(at),
                Volume {
                    margin_m: 2.0,
                    ..Volume::new(VolumeShape::Sphere { radius_m: 1.0 })
                },
            ));
        }
        let mut volumes = Volumes::new(world);
        let mut weighed = VolumeWeights::new();
        // The camera panning across the volumes, at most seven of them weighing something at once.
        let mut pan = |world: &mut World| {
            for step in 0..20_u8 {
                let target = Vec3::new(40.0 + f32::from(step) * 0.5, 0.0, 0.0);
                weigh_volumes(world, target, &mut volumes, &mut weighed);
            }
        };
        // Warm: both the resource's storage and the kept one grow.
        pan(world);
        let calls = allocator_calls(|| pan(world));
        assert!(
            allocator_calls(|| drop(std::hint::black_box(vec![0_u8; 1]))) > 0,
            "the counter counts"
        );
        assert_eq!(calls, 0, "weighing called the allocator");
        assert!(
            !world
                .resource::<VolumeWeights>()
                .expect("added")
                .as_slice()
                .is_empty()
        );
    }
}
