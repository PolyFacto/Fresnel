//! Handles to despawned entities, and handles from another world.

use fresnel_ecs::{Entity, Error, World};

use crate::common::{Health, Team};

/// A world, and a handle to an entity of it that was despawned.
fn world_with_stale_handle() -> (World, Entity) {
    let mut world = World::new();
    let stale = world.spawn((Health(1),));
    world.despawn(stale).expect("alive");
    (world, stale)
}

#[test]
fn stale_handle_is_rejected_by_every_operation() {
    let (mut world, stale) = world_with_stale_handle();
    let not_alive = Err(Error::NotAlive { entity: stale });
    assert!(!world.is_alive(stale));
    assert_eq!(world.despawn(stale), not_alive);
    assert_eq!(world.insert(stale, Team(1)), not_alive.map(|()| None));
    assert_eq!(world.remove::<Health>(stale), not_alive.map(|()| None));
    assert_eq!(world.get::<Health>(stale), None);
    assert_eq!(world.get_mut::<Health>(stale), None);
}

#[test]
fn stale_handle_does_not_reach_the_entity_that_reuses_its_slot() {
    let (mut world, stale) = world_with_stale_handle();
    let reused = world.spawn((Health(2),));
    assert_ne!(reused, stale);
    assert!(world.is_alive(reused));
    assert!(!world.is_alive(stale));
    assert_eq!(world.get::<Health>(stale), None);
    assert_eq!(world.despawn(stale), Err(Error::NotAlive { entity: stale }));
    assert_eq!(world.get::<Health>(reused), Some(&Health(2)));
}

#[test]
fn slot_reused_many_times_never_revives_an_old_handle() {
    let mut world = World::new();
    let handles: Vec<_> = (0..100)
        .map(|_| {
            let entity = world.spawn(());
            world.despawn(entity).expect("alive");
            entity
        })
        .collect();
    let mut sorted = handles.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), handles.len(), "every handle is unique");
    assert!(handles.iter().all(|&handle| !world.is_alive(handle)));
}

#[test]
fn handle_from_another_world_is_rejected() {
    let mut other = World::new();
    let foreign = other.spawn((Health(1),));
    let world = World::new();
    assert!(!world.is_alive(foreign));
    assert_eq!(world.get::<Health>(foreign), None);
}
