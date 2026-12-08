//! Spawning and despawning entities.

use fresnel_ecs::{Error, World};

use crate::common::{Frozen, Health, Position, Team, position};

#[test]
fn spawned_entity_is_alive_with_its_components() {
    let mut world = World::new();
    let entity = world.spawn((position(1.0), Health(10)));
    assert!(world.is_alive(entity));
    assert_eq!(world.get::<Position>(entity), Some(&position(1.0)));
    assert_eq!(world.get::<Health>(entity), Some(&Health(10)));
    assert_eq!(world.get::<Team>(entity), None);
}

#[test]
fn entity_can_be_spawned_without_components() {
    let mut world = World::new();
    let entity = world.spawn(());
    assert!(world.is_alive(entity));
    assert_eq!(world.get::<Position>(entity), None);
}

#[test]
fn tuple_order_does_not_matter() {
    let mut world = World::new();
    let first = world.spawn((Health(1), position(1.0), Team(1)));
    let second = world.spawn((Team(2), Health(2), position(2.0)));
    assert_eq!(world.get::<Health>(first), Some(&Health(1)));
    assert_eq!(world.get::<Team>(first), Some(&Team(1)));
    assert_eq!(world.get::<Position>(second), Some(&position(2.0)));
    assert_eq!(world.get::<Team>(second), Some(&Team(2)));
}

#[test]
fn despawned_entity_is_not_alive() {
    let mut world = World::new();
    let entity = world.spawn((Health(1),));
    assert_eq!(world.despawn(entity), Ok(()));
    assert!(!world.is_alive(entity));
    assert_eq!(world.get::<Health>(entity), None);
}

#[test]
fn len_counts_live_entities() {
    let mut world = World::new();
    assert!(world.is_empty());
    let first = world.spawn((Health(1),));
    world.spawn(());
    assert_eq!(world.len(), 2);
    world.despawn(first).expect("alive");
    assert_eq!(world.len(), 1);
}

#[test]
fn despawn_keeps_the_other_entities_of_the_archetype() {
    let mut world = World::new();
    let entities: Vec<_> = (0..4u32)
        .map(|index| world.spawn((Health(index),)))
        .collect();
    world.despawn(entities[1]).expect("alive");
    for (index, &entity) in (0..4u32).zip(&entities) {
        if index != 1 {
            assert_eq!(world.get::<Health>(entity), Some(&Health(index)));
        }
    }
}

#[test]
fn zero_sized_components_are_stored() {
    let mut world = World::new();
    let entity = world.spawn((Frozen, Health(3)));
    assert_eq!(world.get::<Frozen>(entity), Some(&Frozen));
    assert_eq!(world.remove::<Frozen>(entity), Ok(Some(Frozen)));
    assert_eq!(world.get::<Health>(entity), Some(&Health(3)));
}

#[test]
fn get_mut_changes_the_stored_value() {
    let mut world = World::new();
    let entity = world.spawn((Health(10),));
    world.get_mut::<Health>(entity).expect("has health").0 = 7;
    assert_eq!(world.get::<Health>(entity), Some(&Health(7)));
}

#[test]
#[should_panic(expected = "twice")]
fn bundle_with_a_duplicate_component_panics() {
    World::new().spawn((Health(1), Health(2)));
}

#[test]
fn errors_name_the_entity() {
    let mut world = World::new();
    let entity = world.spawn(());
    world.despawn(entity).expect("alive");
    let error = world.despawn(entity).expect_err("already despawned");
    assert_eq!(error, Error::NotAlive { entity });
    assert!(error.to_string().contains(&entity.to_string()));
}
