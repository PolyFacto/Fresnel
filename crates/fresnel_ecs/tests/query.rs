//! Tests of the queries.

use fresnel_ecs::{Component, Entity, World};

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

/// Spawns entities in several archetypes, and returns them.
fn populated_world() -> (World, Vec<Entity>) {
    let mut world = World::new();
    let entities = vec![
        world.spawn(Position(0)),
        world.spawn((Position(1), Velocity(10))),
        world.spawn((Velocity(20), Position(2), Health(3))),
        world.spawn((Velocity(30), Player)),
        world.spawn(()),
        world.spawn((Position(5), Velocity(50))),
    ];
    (world, entities)
}

#[test]
fn queries_visit_the_entities_with_every_component() {
    let (mut world, entities) = populated_world();

    let mut visited: Vec<_> = world
        .query::<(Entity, &Position, &Velocity)>()
        .map(|(entity, position, velocity)| (entity, position.0, velocity.0))
        .collect();
    visited.sort_unstable();

    assert_eq!(
        visited,
        vec![
            (entities[1], 1, 10),
            (entities[2], 2, 20),
            (entities[5], 5, 50)
        ]
    );
}

#[test]
fn single_term_queries_visit_every_holder() {
    let (mut world, entities) = populated_world();

    let mut positions: Vec<_> = world.query::<&Position>().map(|p| p.0).collect();
    positions.sort_unstable();
    assert_eq!(positions, vec![0, 1, 2, 5]);

    let mut all: Vec<_> = world.query::<Entity>().collect();
    all.sort_unstable();
    assert_eq!(all, entities);
}

#[test]
fn queries_write_components() {
    let (mut world, entities) = populated_world();

    for (position, velocity) in world.query::<(&mut Position, &Velocity)>() {
        position.0 += velocity.0;
    }

    assert_eq!(world.get::<Position>(entities[0]), Some(&Position(0)));
    assert_eq!(world.get::<Position>(entities[1]), Some(&Position(11)));
    assert_eq!(world.get::<Position>(entities[2]), Some(&Position(22)));
    assert_eq!(world.get::<Position>(entities[5]), Some(&Position(55)));
}

#[test]
fn queries_name_terms_in_any_order() {
    let (mut world, _) = populated_world();

    let mut visited: Vec<_> = world
        .query::<(&Velocity, &mut Health, &Position, Entity)>()
        .map(|(velocity, health, position, _)| (velocity.0, health.0, position.0))
        .collect();
    visited.sort_unstable();

    assert_eq!(visited, vec![(20, 3, 2)]);
}

#[test]
fn queries_of_components_never_added_visit_nothing() {
    #[derive(Debug)]
    struct Unused;
    impl Component for Unused {}

    let (mut world, _) = populated_world();

    assert_eq!(world.query::<&Unused>().count(), 0);
    assert_eq!(world.query::<(&Position, &mut Unused)>().count(), 0);
}

#[test]
fn queries_follow_structural_changes() {
    let (mut world, entities) = populated_world();

    world.remove::<Velocity>(entities[1]);
    world.despawn(entities[2]);
    world.insert(entities[0], Velocity(7));

    let mut visited: Vec<_> = world
        .query::<(Entity, &Position, &Velocity)>()
        .map(|(entity, position, velocity)| (entity, position.0, velocity.0))
        .collect();
    visited.sort_unstable();

    assert_eq!(visited, vec![(entities[0], 0, 7), (entities[5], 5, 50)]);
}

#[test]
fn queries_visit_zero_sized_components() {
    let (mut world, entities) = populated_world();

    let players: Vec<_> = world.query::<(Entity, &Player)>().map(|(e, _)| e).collect();

    assert_eq!(players, vec![entities[3]]);
}

#[test]
#[should_panic(expected = "at most once")]
fn queries_name_each_component_once() {
    let (mut world, _) = populated_world();
    world.query::<(&mut Position, &Position)>();
}

#[test]
#[should_panic(expected = "at most once")]
fn queries_name_each_component_once_even_if_never_added() {
    #[derive(Debug)]
    struct Unused;
    impl Component for Unused {}

    let mut world = World::new();
    world.query::<(&Unused, &mut Unused)>();
}

#[test]
#[should_panic(expected = "at most once")]
fn queries_name_entity_once() {
    let mut world = World::new();
    world.query::<(Entity, Entity)>();
}
