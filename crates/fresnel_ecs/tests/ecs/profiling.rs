//! Counters of the world (`profiling` feature).

use fresnel_core::profile::{FrameProfile, collect_frame};
use fresnel_ecs::World;

use crate::common::{Health, Team};

/// The value of counter `name` in `frame`, if it was recorded.
fn counter(frame: &FrameProfile, name: &str) -> Option<u64> {
    frame
        .counters()
        .iter()
        .find(|sample| sample.name() == name)
        .map(|sample| sample.value())
}

#[test]
fn world_counts_spawns_despawns_and_moves() {
    let mut world = World::new();
    let entity = world.spawn((Health(1),));
    world.insert(entity, Team(1)).expect("alive");
    world.remove::<Team>(entity).expect("alive");
    world.despawn(entity).expect("alive");
    let mut frame = FrameProfile::new();
    collect_frame(&mut frame);
    // Other tests of this binary run at the same time and add to the same counters: only lower bounds hold.
    assert!(counter(&frame, "ecs.spawned").is_some_and(|count| count >= 1));
    assert!(counter(&frame, "ecs.despawned").is_some_and(|count| count >= 1));
    assert!(counter(&frame, "ecs.archetype_moves").is_some_and(|count| count >= 2));
}
