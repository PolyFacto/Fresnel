//! Queries: which entities they visit, what they yield, and the access they reject.

use std::sync::atomic::{AtomicU64, Ordering};

use fresnel_ecs::{Component, Entity, QueryState, With, Without, World};
use fresnel_jobs::JobSystem;

use crate::common::{Frozen, Health, Position, Team, pool, position, scaled};

/// Worker counts the parallel tests run on: one worker runs every batch itself, four share them.
const WORKER_COUNTS: [usize; 2] = [1, 4];
/// Batch lengths of the parallel tests: one row per batch, uneven batches, and batches larger than the archetypes.
const BATCH_LENGTHS: [usize; 3] = [1, 7, 1_000];
/// Entities of the parallel tests, spread over several archetypes.
const PARALLEL_ENTITY_COUNT: usize = scaled(2_000, 40);

/// How many times a parallel loop visited an entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Visits(u32);
impl Component for Visits {}

/// A world holding one entity of each archetype the tests filter on.
struct Fixture {
    world: World,
    /// `(Position, Health)`.
    healthy: Entity,
    /// `(Position, Health, Frozen)`.
    frozen: Entity,
    /// `(Position, Team)`.
    teammate: Entity,
    /// `(Health,)`.
    bodiless: Entity,
    /// No component.
    bare: Entity,
}

impl Fixture {
    fn new() -> Self {
        let mut world = World::new();
        let healthy = world.spawn((position(1.0), Health(10)));
        let frozen = world.spawn((position(2.0), Health(20), Frozen));
        let teammate = world.spawn((position(3.0), Team(3)));
        let bodiless = world.spawn((Health(40),));
        let bare = world.spawn(());
        Self {
            world,
            healthy,
            frozen,
            teammate,
            bodiless,
            bare,
        }
    }
}

/// The items of `items`, sorted: queries visit rows in no particular order.
fn sorted<T: PartialOrd>(items: impl Iterator<Item = T>) -> Vec<T> {
    let mut items: Vec<T> = items.collect();
    items.sort_by(|a, b| a.partial_cmp(b).expect("test items are comparable"));
    items
}

/// The entities `query` visits in `world`, sorted.
fn visited<F: fresnel_ecs::QueryFilter>(
    query: &mut QueryState<Entity, F>,
    world: &World,
) -> Vec<Entity> {
    sorted(query.iter(world))
}

#[test]
fn query_visits_the_entities_that_have_every_component() {
    let mut fixture = Fixture::new();
    let mut query = QueryState::<(Entity, &Position, &Health)>::new(&mut fixture.world);
    let items: Vec<_> = sorted(
        query
            .iter(&fixture.world)
            .map(|(entity, position, health)| (entity, position.x_m, health.0)),
    );
    assert_eq!(
        items,
        [(fixture.healthy, 1.0, 10), (fixture.frozen, 2.0, 20)]
    );
}

#[test]
fn entity_query_visits_every_entity() {
    let mut fixture = Fixture::new();
    let mut query = QueryState::<Entity>::new(&mut fixture.world);
    let expected = sorted(
        [
            fixture.healthy,
            fixture.frozen,
            fixture.teammate,
            fixture.bodiless,
            fixture.bare,
        ]
        .into_iter(),
    );
    assert_eq!(visited(&mut query, &fixture.world), expected);
}

#[test]
fn with_filter_keeps_the_entities_that_have_the_component() {
    let mut fixture = Fixture::new();
    let mut query = QueryState::<Entity, With<Frozen>>::new(&mut fixture.world);
    assert_eq!(visited(&mut query, &fixture.world), [fixture.frozen]);
}

#[test]
fn without_filter_drops_the_entities_that_have_the_component() {
    let mut fixture = Fixture::new();
    let mut query =
        QueryState::<Entity, (With<Position>, Without<Frozen>)>::new(&mut fixture.world);
    let expected = sorted([fixture.healthy, fixture.teammate].into_iter());
    assert_eq!(visited(&mut query, &fixture.world), expected);
}

#[test]
fn filter_on_a_component_no_entity_has_matches_accordingly() {
    struct Unused;
    impl Component for Unused {}
    let mut fixture = Fixture::new();
    let mut required = QueryState::<Entity, With<Unused>>::new(&mut fixture.world);
    assert!(visited(&mut required, &fixture.world).is_empty());
    let mut excluded = QueryState::<Entity, Without<Unused>>::new(&mut fixture.world);
    assert_eq!(
        visited(&mut excluded, &fixture.world).len(),
        fixture.world.len()
    );
}

#[test]
fn optional_component_is_none_when_absent() {
    let mut fixture = Fixture::new();
    let mut query = QueryState::<(Entity, &Position, Option<&Health>)>::new(&mut fixture.world);
    let items = sorted(
        query
            .iter(&fixture.world)
            .map(|(entity, position, health)| {
                (entity, position.x_m, health.map(|health| health.0))
            }),
    );
    let expected = sorted(
        [
            (fixture.healthy, 1.0, Some(10)),
            (fixture.frozen, 2.0, Some(20)),
            (fixture.teammate, 3.0, None),
        ]
        .into_iter(),
    );
    assert_eq!(items, expected);
}

#[test]
fn optional_mutable_component_is_written_where_present() {
    let mut fixture = Fixture::new();
    let mut query = QueryState::<(&Position, Option<&mut Health>)>::new(&mut fixture.world);
    let mut visited = 0;
    for (_, health) in query.iter_mut(&mut fixture.world) {
        visited += 1;
        if let Some(health) = health {
            health.0 += 1;
        }
    }
    assert_eq!(visited, 3);
    let world = &fixture.world;
    assert_eq!(world.get::<Health>(fixture.healthy), Some(&Health(11)));
    assert_eq!(world.get::<Health>(fixture.frozen), Some(&Health(21)));
    assert_eq!(world.get::<Health>(fixture.bodiless), Some(&Health(40)));
}

#[test]
fn written_components_are_visible_after_the_iteration() {
    let mut fixture = Fixture::new();
    let mut query = QueryState::<(&mut Position, &Health)>::new(&mut fixture.world);
    for (position, health) in query.iter_mut(&mut fixture.world) {
        position.x_m += health.0 as f32;
    }
    let x_m = |entity| {
        fixture
            .world
            .get::<Position>(entity)
            .map(|position| position.x_m)
    };
    assert_eq!(x_m(fixture.healthy), Some(11.0));
    assert_eq!(x_m(fixture.frozen), Some(22.0));
    assert_eq!(x_m(fixture.teammate), Some(3.0));
}

#[test]
fn archetypes_created_after_the_query_are_visited() {
    let mut fixture = Fixture::new();
    let mut query = QueryState::<Entity, With<Health>>::new(&mut fixture.world);
    assert_eq!(visited(&mut query, &fixture.world).len(), 3);
    let newcomer = fixture.world.spawn((Health(5), Team(5)));
    fixture
        .world
        .insert(fixture.teammate, Health(6))
        .expect("the teammate is alive");
    fixture
        .world
        .insert(fixture.healthy, Team(7))
        .expect("the healthy entity is alive");
    let expected = sorted(
        [
            fixture.healthy,
            fixture.frozen,
            fixture.teammate,
            fixture.bodiless,
            newcomer,
        ]
        .into_iter(),
    );
    assert_eq!(visited(&mut query, &fixture.world), expected);
}

#[test]
fn despawned_entities_are_not_visited() {
    let mut fixture = Fixture::new();
    let mut query = QueryState::<Entity, With<Health>>::new(&mut fixture.world);
    fixture.world.despawn(fixture.frozen).expect("alive");
    fixture.world.despawn(fixture.bodiless).expect("alive");
    assert_eq!(visited(&mut query, &fixture.world), [fixture.healthy]);
}

#[test]
#[should_panic(expected = "names component")]
fn query_reading_a_component_it_writes_panics() {
    let _ = QueryState::<(&mut Health, &Health)>::new(&mut World::new());
}

#[test]
#[should_panic(expected = "names component")]
fn query_writing_a_component_twice_panics() {
    let _ = QueryState::<(&mut Health, Option<&mut Health>)>::new(&mut World::new());
}

#[test]
#[should_panic(expected = "names component")]
fn query_naming_a_component_twice_in_nested_tuples_panics() {
    let _ = QueryState::<(&Health, (Entity, &Health))>::new(&mut World::new());
}

#[test]
fn filter_may_name_a_component_the_query_writes() {
    let mut fixture = Fixture::new();
    let mut query = QueryState::<&mut Health, With<Health>>::new(&mut fixture.world);
    assert_eq!(query.iter_mut(&mut fixture.world).count(), 3);
}

#[test]
#[should_panic(expected = "another world")]
fn query_used_with_another_world_panics() {
    let mut world = World::new();
    let mut query = QueryState::<&Health>::new(&mut world);
    let _ = query.iter(&World::new()).count();
}

/// The parallel tests' world: [`PARALLEL_ENTITY_COUNT`] entities with `Visits(0)` and `Health(index)`, spread
/// over four archetypes by their other components, and one archetype left empty.
fn parallel_world() -> World {
    let mut world = World::new();
    for index in 0..PARALLEL_ENTITY_COUNT {
        let health = Health(u32::try_from(index).expect("test counts fit in 32 bits"));
        let visits = Visits(0);
        match index % 4 {
            0 => world.spawn((visits, health)),
            1 => world.spawn((visits, health, Frozen)),
            2 => world.spawn((visits, health, Team(1))),
            _ => world.spawn((visits, health, Team(1), Frozen)),
        };
    }
    let emptied = world.spawn((Visits(0), Health(0), position(0.0)));
    world.despawn(emptied).expect("just spawned");
    world
}

/// Calls `test` with a pool of each size of [`WORKER_COUNTS`], and each of [`BATCH_LENGTHS`].
fn for_each_pool_and_batch(test: impl Fn(&JobSystem, usize)) {
    for worker_count in WORKER_COUNTS {
        let jobs = pool(worker_count);
        for batch_len in BATCH_LENGTHS {
            test(&jobs, batch_len);
        }
    }
}

#[test]
fn parallel_iteration_visits_every_entity_once() {
    for_each_pool_and_batch(|jobs, batch_len| {
        let mut world = parallel_world();
        let mut query = QueryState::<&mut Visits>::new(&mut world);
        query.par_for_each_mut(&mut world, jobs, batch_len, |visits| visits.0 += 1);
        let mut check = QueryState::<&Visits>::new(&mut world);
        let counts: Vec<u32> = check.iter(&world).map(|visits| visits.0).collect();
        assert_eq!(counts.len(), PARALLEL_ENTITY_COUNT);
        assert!(
            counts.iter().all(|&count| count == 1),
            "batch {batch_len}: every entity visited once"
        );
    });
}

#[test]
fn parallel_iteration_applies_filters_and_reads_the_right_rows() {
    for_each_pool_and_batch(|jobs, batch_len| {
        let mut world = parallel_world();
        let mut query = QueryState::<(&mut Visits, &Health), Without<Frozen>>::new(&mut world);
        query.par_for_each_mut(&mut world, jobs, batch_len, |(visits, health)| {
            visits.0 = health.0;
        });
        let mut check = QueryState::<(&Visits, &Health, Option<&Frozen>)>::new(&mut world);
        for (visits, health, frozen) in check.iter(&world) {
            let expected = if frozen.is_some() { 0 } else { health.0 };
            assert_eq!(visits.0, expected, "batch {batch_len}");
        }
    });
}

#[test]
fn parallel_read_only_iteration_sees_every_entity() {
    for_each_pool_and_batch(|jobs, batch_len| {
        let mut world = parallel_world();
        let mut query = QueryState::<&Health>::new(&mut world);
        let total = AtomicU64::new(0);
        query.par_for_each(&world, jobs, batch_len, |health| {
            total.fetch_add(u64::from(health.0), Ordering::Relaxed);
        });
        let count = PARALLEL_ENTITY_COUNT as u64;
        assert_eq!(
            total.into_inner(),
            count * (count - 1) / 2,
            "batch {batch_len}"
        );
    });
}

#[test]
fn parallel_map_follows_iteration_order() {
    for_each_pool_and_batch(|jobs, batch_len| {
        let mut world = parallel_world();
        let mut query = QueryState::<(Entity, &Health), Without<Frozen>>::new(&mut world);
        // Longer than needed: the map shrinks it.
        let mut mapped = vec![(None, 0); PARALLEL_ENTITY_COUNT];
        query.par_map_into(&world, jobs, batch_len, &mut mapped, |(entity, health)| {
            (Some(entity), health.0)
        });
        let expected: Vec<_> = query
            .iter(&world)
            .map(|(entity, health)| (Some(entity), health.0))
            .collect();
        assert_eq!(expected.len(), PARALLEL_ENTITY_COUNT / 2);
        assert!(mapped == expected, "batch {batch_len}");
    });
}

#[test]
fn parallel_map_of_no_entity_empties_the_output() {
    let jobs = pool(1);
    let mut world = parallel_world();
    let mut query = QueryState::<&Position>::new(&mut world);
    let mut mapped = vec![0_u32; 3];
    query.par_map_into(&world, &jobs, 1, &mut mapped, |_| 1);
    assert!(mapped.is_empty());
}
