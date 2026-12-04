//! Tests of spawning and despawning entities.

use fresnel_ecs::{Component, World};

#[derive(Debug, PartialEq)]
struct Position(i32);
impl Component for Position {}

#[test]
fn spawned_entities_are_alive_and_counted() {
    let mut world = World::new();
    assert!(world.is_empty());

    let a = world.spawn(());
    let b = world.spawn(Position(1));

    assert_ne!(a, b);
    assert!(world.contains(a));
    assert!(world.contains(b));
    assert_eq!(world.len(), 2);
}

#[test]
fn despawned_entities_are_gone() {
    let mut world = World::new();
    let a = world.spawn(Position(1));
    let b = world.spawn(Position(2));

    assert!(world.despawn(a));

    assert!(!world.contains(a));
    assert_eq!(world.get::<Position>(a), None);
    assert_eq!(world.get::<Position>(b), Some(&Position(2)));
    assert_eq!(world.len(), 1);
    assert!(!world.despawn(a), "an entity is despawned once");
}

#[test]
fn reused_indices_get_a_new_generation() {
    let mut world = World::new();
    let old = world.spawn(Position(1));
    world.despawn(old);

    let new = world.spawn(Position(2));

    assert_eq!(new.index(), old.index());
    assert_ne!(new.generation(), old.generation());
    assert!(!world.contains(old));
    assert_eq!(world.get::<Position>(old), None);
    assert_eq!(world.get::<Position>(new), Some(&Position(2)));
    assert!(
        !world.despawn(old),
        "a stale handle does not despawn the new entity"
    );
    assert!(world.contains(new));
}

#[test]
fn handles_of_another_world_are_not_alive() {
    let mut first = World::new();
    let mut second = World::new();
    let entity = first.spawn(());
    let other = second.spawn(());
    second.despawn(other);

    assert!(!second.contains(entity));
    assert!(!second.despawn(entity));
}
