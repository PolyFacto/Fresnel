//! Determinism of the stress scene (ADR 0012): the first scene whose entities read their neighbours, through a
//! spatial grid rebuilt every tick, and whose parallel loops write what the next tick reads. The same seed must
//! give the same world on any number of workers.

#[path = "../examples/stress_scene/horde.rs"]
mod horde;

use std::num::NonZeroUsize;

use fresnel_app::Position;
use fresnel_ecs::{Entity, QueryState, World};
use fresnel_jobs::JobSystem;

/// Enemies of the tests: enough for the parallel loops to split into several batches.
const ENEMY_COUNT: u32 = 2_000;
/// Ticks simulated by each test: the warm-up, then as many again, past the first kills and respawns.
const TICKS: u64 = 2 * horde::WARMUP_TICKS;
/// Seed of the tests.
const SEED: u64 = 0x5EED;
/// Workers of the parallel runs: more than one, whatever the machine running the tests.
const PARALLEL_WORKERS: NonZeroUsize = NonZeroUsize::new(4).expect("4 is not zero");

/// Every enemy's handle and position (as bits), sorted by handle: equal lists mean equal worlds.
fn enemies(world: &mut World) -> Vec<(Entity, [u32; 3])> {
    let mut enemies: Vec<_> = QueryState::<(Entity, &Position)>::new(world)
        .iter(world)
        .map(|(entity, position)| (entity, position.current.to_array().map(f32::to_bits)))
        .collect();
    enemies.sort_unstable_by_key(|&(entity, _)| entity);
    enemies
}

/// The enemies of the scene seeded with `seed`, as the first tick spawned them and after [`TICKS`] more ticks
/// on `workers` workers.
fn enemies_before_and_after(seed: u64, workers: NonZeroUsize) -> [Vec<(Entity, [u32; 3])>; 2] {
    let jobs = JobSystem::with_worker_count(workers).expect("the OS creates the worker threads");
    let mut app = horde::app(seed, ENEMY_COUNT);
    app.run_ticks(1, &jobs)
        .expect("the scene's app holds its resources");
    let before = enemies(app.world_mut());
    app.run_ticks(TICKS, &jobs)
        .expect("the scene's app holds its resources");
    [before, enemies(app.world_mut())]
}

#[test]
fn same_seed_gives_same_horde_on_one_and_several_workers() {
    let [_, single] = enemies_before_and_after(SEED, NonZeroUsize::MIN);
    let [_, parallel] = enemies_before_and_after(SEED, PARALLEL_WORKERS);
    assert!(single == parallel, "the horde depends on the workers");
}

#[test]
fn other_seed_gives_other_horde() {
    let [_, reference] = enemies_before_and_after(SEED, PARALLEL_WORKERS);
    let [_, other] = enemies_before_and_after(SEED + 1, PARALLEL_WORKERS);
    assert!(reference != other, "the seed changes nothing");
}

#[test]
fn killed_enemies_respawn_and_the_horde_keeps_its_size() {
    let [before, after] = enemies_before_and_after(SEED, PARALLEL_WORKERS);
    assert_eq!(before.len(), ENEMY_COUNT as usize);
    assert_eq!(after.len(), before.len());
    let respawned = after
        .iter()
        .filter(|(entity, _)| before.binary_search_by_key(entity, |&(e, _)| e).is_err())
        .count();
    assert!(respawned > 0, "no enemy was killed and respawned");
}

#[test]
fn a_spawn_order_replaces_the_horde_with_one_of_the_size_ordered() {
    let jobs =
        JobSystem::with_worker_count(PARALLEL_WORKERS).expect("the OS creates the worker threads");
    let mut app = horde::app(SEED, ENEMY_COUNT);
    app.run_ticks(horde::WARMUP_TICKS, &jobs)
        .expect("the scene's app holds its resources");
    let before = enemies(app.world_mut());
    let enemy_count = ENEMY_COUNT / 2;
    app.send_input(horde::SpawnHorde { enemy_count });
    app.run_ticks(1, &jobs)
        .expect("the scene's app holds its resources");
    let after = enemies(app.world_mut());
    assert_eq!(after.len(), enemy_count as usize);
    assert!(
        after
            .iter()
            .all(|(entity, _)| before.binary_search_by_key(entity, |&(e, _)| e).is_err()),
        "an enemy of the previous horde is still there"
    );
}
