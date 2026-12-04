//! Tests of adding components to entities, removing them, and dropping them.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use fresnel_ecs::{Component, World};

#[derive(Debug, PartialEq)]
struct Position(i32);
impl Component for Position {}

#[derive(Debug, PartialEq)]
struct Velocity(i32);
impl Component for Velocity {}

#[derive(Debug, PartialEq)]
struct Health(u8);
impl Component for Health {}

#[derive(Debug, PartialEq)]
struct Player;
impl Component for Player {}

/// Counts the values of it that were dropped.
struct Tracked(Arc<AtomicUsize>);
impl Component for Tracked {}

impl Drop for Tracked {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn spawned_components_can_be_read_and_written() {
    let mut world = World::new();
    let entity = world.spawn((Position(1), (Velocity(2), Player)));

    assert_eq!(world.get::<Position>(entity), Some(&Position(1)));
    assert_eq!(world.get::<Velocity>(entity), Some(&Velocity(2)));
    assert_eq!(world.get::<Player>(entity), Some(&Player));
    assert_eq!(world.get::<Health>(entity), None);

    if let Some(position) = world.get_mut::<Position>(entity) {
        position.0 = 5;
    }
    assert_eq!(world.get::<Position>(entity), Some(&Position(5)));
}

#[test]
#[should_panic(expected = "twice")]
fn a_bundle_holds_each_component_once() {
    let mut world = World::new();
    world.spawn((Position(1), Velocity(2), Position(3)));
}

#[test]
fn inserting_adds_or_replaces_a_component() {
    let mut world = World::new();
    let entity = world.spawn(Position(1));

    assert_eq!(world.insert(entity, Velocity(2)), None);
    assert_eq!(world.insert(entity, Velocity(3)), Some(Velocity(2)));

    assert_eq!(world.get::<Position>(entity), Some(&Position(1)));
    assert_eq!(world.get::<Velocity>(entity), Some(&Velocity(3)));
}

#[test]
#[should_panic(expected = "living entities")]
fn inserting_on_a_despawned_entity_panics() {
    let mut world = World::new();
    let entity = world.spawn(());
    world.despawn(entity);
    world.insert(entity, Position(1));
}

#[test]
fn removing_returns_the_component() {
    let mut world = World::new();
    let entity = world.spawn((Position(1), Velocity(2)));

    assert_eq!(world.remove::<Velocity>(entity), Some(Velocity(2)));
    assert_eq!(world.remove::<Velocity>(entity), None);
    assert_eq!(world.remove::<Health>(entity), None, "never registered");

    assert_eq!(world.get::<Position>(entity), Some(&Position(1)));
    assert_eq!(world.get::<Velocity>(entity), None);
}

#[test]
fn removing_from_a_despawned_entity_returns_none() {
    let mut world = World::new();
    let entity = world.spawn(Position(1));
    world.despawn(entity);

    assert_eq!(world.remove::<Position>(entity), None);
}

#[test]
fn moving_an_entity_keeps_the_other_entities_intact() {
    let mut world = World::new();
    let entities: Vec<_> = (0..4)
        .map(|i| world.spawn((Position(i), Velocity(i * 10))))
        .collect();

    // The first entity leaves its archetype, and the last one takes its row.
    world.insert(entities[0], Health(1));
    world.remove::<Velocity>(entities[1]);
    world.despawn(entities[2]);

    assert_eq!(world.get::<Position>(entities[0]), Some(&Position(0)));
    assert_eq!(world.get::<Velocity>(entities[0]), Some(&Velocity(0)));
    assert_eq!(world.get::<Health>(entities[0]), Some(&Health(1)));
    assert_eq!(world.get::<Position>(entities[1]), Some(&Position(1)));
    assert_eq!(world.get::<Velocity>(entities[1]), None);
    assert!(!world.contains(entities[2]));
    assert_eq!(world.get::<Position>(entities[3]), Some(&Position(3)));
    assert_eq!(world.get::<Velocity>(entities[3]), Some(&Velocity(30)));
}

#[test]
fn components_are_dropped_once() {
    let drops = Arc::new(AtomicUsize::new(0));
    let tracked = || Tracked(Arc::clone(&drops));
    let mut world = World::new();

    let despawned = world.spawn((tracked(), Position(1)));
    let moved = world.spawn(tracked());
    let replaced = world.spawn(tracked());
    let removed = world.spawn(tracked());
    world.spawn(tracked());

    world.despawn(despawned);
    assert_eq!(drops.load(Ordering::Relaxed), 1, "despawning drops");

    world.insert(moved, Position(2));
    world.remove::<Position>(moved);
    assert_eq!(drops.load(Ordering::Relaxed), 1, "moving does not drop");

    drop(world.insert(replaced, tracked()));
    assert_eq!(
        drops.load(Ordering::Relaxed),
        2,
        "replacing gives back the old value"
    );

    drop(world.remove::<Tracked>(removed));
    assert_eq!(
        drops.load(Ordering::Relaxed),
        3,
        "removing gives back the value"
    );

    drop(world);
    assert_eq!(
        drops.load(Ordering::Relaxed),
        6,
        "dropping the world drops the rest"
    );
}

/// Panics when dropped, if its flag is set.
struct Bomb(bool);
impl Component for Bomb {}

impl Drop for Bomb {
    fn drop(&mut self) {
        assert!(!self.0, "the bomb went off");
    }
}

#[test]
fn a_panicking_drop_leaves_the_world_consistent() {
    let mut world = World::new();
    let exploding = world.spawn((Position(0), Bomb(true), Velocity(0)));
    let other = world.spawn((Position(1), Bomb(false), Velocity(1)));

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        world.despawn(exploding);
    }));

    assert!(result.is_err(), "the panic of the drop is resumed");
    assert!(!world.contains(exploding));
    assert_eq!(world.len(), 1);
    assert_eq!(world.get::<Position>(other), Some(&Position(1)));
    assert_eq!(world.get::<Velocity>(other), Some(&Velocity(1)));
    let visited: Vec<_> = world
        .query::<(fresnel_ecs::Entity, &Position, &Velocity)>()
        .map(|(entity, position, velocity)| (entity, position.0, velocity.0))
        .collect();
    assert_eq!(visited, vec![(other, 1, 1)]);
}

/// The number of random changes, fewer under Miri, which is much slower.
const RANDOM_STEPS: i32 = if cfg!(miri) { 200 } else { 2000 };

/// Spawns, despawns, inserts and removes at random, and checks the world against a plain model
/// after each step.
#[test]
fn random_changes_match_a_model() {
    #[derive(Clone, Copy, Default, PartialEq, Debug)]
    struct Model {
        position: Option<i32>,
        velocity: Option<i32>,
        health: Option<u8>,
    }

    let mut world = World::new();
    let mut model: Vec<(fresnel_ecs::Entity, Model)> = Vec::new();
    // A linear congruential generator: the test needs no quality, only a fixed sequence.
    let mut state: u64 = 12345;
    let mut next = |bound: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(state >> 33).unwrap() % bound
    };

    for value in 0..RANDOM_STEPS {
        let action = next(6);
        if model.is_empty() || action == 0 {
            let entity = world.spawn(Position(value));
            model.push((
                entity,
                Model {
                    position: Some(value),
                    ..Model::default()
                },
            ));
            continue;
        }
        let pick = next(model.len());
        let (entity, expected) = &mut model[pick];
        let entity = *entity;
        match action {
            1 => {
                assert!(world.despawn(entity));
                model.swap_remove(pick);
            }
            2 => {
                let old = world.insert(entity, Velocity(value)).map(|v| v.0);
                assert_eq!(old, expected.velocity.replace(value));
            }
            3 => {
                let old = world.insert(entity, Health(u8::try_from(value % 200).unwrap()));
                assert_eq!(
                    old.map(|h| h.0),
                    expected.health.replace(u8::try_from(value % 200).unwrap())
                );
            }
            4 => {
                let old = world.remove::<Velocity>(entity).map(|v| v.0);
                assert_eq!(old, expected.velocity.take());
            }
            _ => {
                let old = world.remove::<Position>(entity).map(|p| p.0);
                assert_eq!(old, expected.position.take());
            }
        }

        assert_eq!(world.len(), model.len());
        for (entity, expected) in &model {
            let actual = Model {
                position: world.get::<Position>(*entity).map(|p| p.0),
                velocity: world.get::<Velocity>(*entity).map(|v| v.0),
                health: world.get::<Health>(*entity).map(|h| h.0),
            };
            assert_eq!(actual, *expected);
        }
    }
}
