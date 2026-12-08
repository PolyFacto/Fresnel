//! Counters of the world and zones of the schedule (`profiling` feature).

use std::sync::{Mutex, MutexGuard, PoisonError};

use fresnel_core::profile::{FrameProfile, collect_frame};
use fresnel_ecs::{Commands, Query, Schedule, World};

use crate::common::{Health, Team, pool};

/// Held by the tests of this module: a collection takes every thread's zones and resets every counter, so two
/// tests collecting at the same time would take each other's data.
static COLLECTION: Mutex<()> = Mutex::new(());

/// Waits until no other test of this module collects.
fn exclusive_collection() -> MutexGuard<'static, ()> {
    COLLECTION.lock().unwrap_or_else(PoisonError::into_inner)
}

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
    let _collection = exclusive_collection();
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

#[test]
fn schedule_records_a_zone_per_stage_system_and_command_application() {
    let _collection = exclusive_collection();
    let mut world = World::new();
    let mut schedule = Schedule::new();
    let stage = schedule.add_stage("test.profiled_stage");
    schedule.add_system(
        &mut world,
        stage,
        "test.profiled_system",
        |_: Query<&Health>| {},
    );
    schedule.add_system(
        &mut world,
        stage,
        "test.profiled_commands",
        |_: Commands| {},
    );
    let mut frame = FrameProfile::new();
    collect_frame(&mut frame);
    schedule
        .run(&mut world, &pool(2))
        .expect("no resource needed");
    collect_frame(&mut frame);
    let zones: Vec<&str> = frame
        .threads()
        .iter()
        .flat_map(|thread| thread.zones().iter().map(|zone| zone.name()))
        .collect();
    for name in [
        "test.profiled_stage",
        "test.profiled_system",
        "test.profiled_commands",
        "ecs.commands",
    ] {
        assert!(zones.contains(&name), "zone {name} missing from {zones:?}");
    }
}
