//! Inserting and removing components, which moves entities between archetypes.

use fresnel_ecs::World;

use crate::common::{Frozen, Health, Position, Team, position};

#[test]
fn insert_adds_a_component_and_keeps_the_others() {
    let mut world = World::new();
    let entity = world.spawn((position(1.0), Team(2)));
    assert_eq!(world.insert(entity, Health(3)), Ok(None));
    assert_eq!(world.get::<Position>(entity), Some(&position(1.0)));
    assert_eq!(world.get::<Team>(entity), Some(&Team(2)));
    assert_eq!(world.get::<Health>(entity), Some(&Health(3)));
}

#[test]
fn insert_of_a_present_component_replaces_it() {
    let mut world = World::new();
    let entity = world.spawn((Health(1), Team(1)));
    assert_eq!(world.insert(entity, Health(2)), Ok(Some(Health(1))));
    assert_eq!(world.get::<Health>(entity), Some(&Health(2)));
    assert_eq!(world.get::<Team>(entity), Some(&Team(1)));
}

#[test]
fn remove_returns_the_component_and_keeps_the_others() {
    let mut world = World::new();
    let entity = world.spawn((position(1.0), Health(2), Team(3)));
    assert_eq!(world.remove::<Health>(entity), Ok(Some(Health(2))));
    assert_eq!(world.get::<Health>(entity), None);
    assert_eq!(world.get::<Position>(entity), Some(&position(1.0)));
    assert_eq!(world.get::<Team>(entity), Some(&Team(3)));
}

#[test]
fn remove_of_a_missing_component_returns_none() {
    let mut world = World::new();
    let entity = world.spawn((Health(1),));
    assert_eq!(world.remove::<Team>(entity), Ok(None));
    assert_eq!(world.get::<Health>(entity), Some(&Health(1)));
}

#[test]
fn removing_every_component_leaves_a_live_entity() {
    let mut world = World::new();
    let entity = world.spawn((Health(1),));
    assert_eq!(world.remove::<Health>(entity), Ok(Some(Health(1))));
    assert!(world.is_alive(entity));
    assert_eq!(world.insert(entity, Team(4)), Ok(None));
    assert_eq!(world.get::<Team>(entity), Some(&Team(4)));
}

#[test]
fn moving_an_entity_keeps_its_former_neighbours_intact() {
    let mut world = World::new();
    let entities: Vec<_> = (0..5u32)
        .map(|index| world.spawn((Health(index), Team(1))))
        .collect();
    world.insert(entities[0], Frozen).expect("alive");
    world.remove::<Team>(entities[2]).expect("alive");
    for (index, &entity) in (0..5u32).zip(&entities) {
        assert_eq!(world.get::<Health>(entity), Some(&Health(index)));
    }
    assert_eq!(world.get::<Frozen>(entities[0]), Some(&Frozen));
    assert_eq!(world.get::<Team>(entities[2]), None);
    assert_eq!(world.get::<Team>(entities[4]), Some(&Team(1)));
}

#[test]
fn back_and_forth_moves_keep_values() {
    let mut world = World::new();
    let entity = world.spawn((position(5.0),));
    for round in 0..10u32 {
        world.insert(entity, Health(round)).expect("alive");
        world.insert(entity, Frozen).expect("alive");
        assert_eq!(world.remove::<Health>(entity), Ok(Some(Health(round))));
        assert_eq!(world.remove::<Frozen>(entity), Ok(Some(Frozen)));
    }
    assert_eq!(world.get::<Position>(entity), Some(&position(5.0)));
}
