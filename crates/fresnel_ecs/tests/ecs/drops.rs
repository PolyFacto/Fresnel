//! Components are dropped exactly once, whatever happens to their entity.

use fresnel_ecs::World;

use crate::common::{DropCounter, Health, Team};

#[test]
fn despawn_drops_the_components() {
    let counter = DropCounter::default();
    let mut world = World::new();
    let entity = world.spawn((counter.clone(), Health(1)));
    world.despawn(entity).expect("alive");
    assert_eq!(counter.drops(), 1);
}

#[test]
fn moves_do_not_drop_the_components() {
    let counter = DropCounter::default();
    let mut world = World::new();
    let entity = world.spawn((counter.clone(),));
    world.insert(entity, Health(1)).expect("alive");
    world.remove::<Health>(entity).expect("alive");
    world.insert(entity, Team(1)).expect("alive");
    assert_eq!(counter.drops(), 0);
}

#[test]
fn replaced_and_removed_components_go_to_the_caller() {
    let counter = DropCounter::default();
    let mut world = World::new();
    let entity = world.spawn((counter.clone(),));
    let replaced = world.insert(entity, counter.clone()).expect("alive");
    assert_eq!(
        counter.drops(),
        0,
        "the replaced value is returned, not dropped"
    );
    drop(replaced);
    assert_eq!(counter.drops(), 1);
    let removed = world.remove::<DropCounter>(entity).expect("alive");
    drop(removed);
    assert_eq!(counter.drops(), 2);
}

#[test]
fn dropping_the_world_drops_every_component() {
    let counter = DropCounter::default();
    let mut world = World::new();
    for _ in 0..3 {
        world.spawn((counter.clone(),));
    }
    let moved = world.spawn((counter.clone(),));
    world.insert(moved, Health(1)).expect("alive");
    drop(world);
    assert_eq!(counter.drops(), 4);
}
