//! Deferred commands: applied at the end of their stage, in an order that does not depend on the threads.

use fresnel_ecs::{Commands, Entity, Query, QueryState, Schedule, StageId, World};

use crate::common::{Frozen, Health, Team, pool, scaled};

/// Entities each spawning system of the order test spawns.
const SPAWN_COUNT: usize = scaled(100, 5);

/// A schedule with one stage, for `world`.
fn one_stage() -> (Schedule, StageId) {
    let mut schedule = Schedule::new();
    let stage = schedule.add_stage("test.stage");
    (schedule, stage)
}

/// Runs `schedule` once on `world`, on four workers.
fn run_once(schedule: &mut Schedule, world: &mut World) {
    schedule.run(world, &pool(4)).expect("no resource needed");
}

#[test]
fn commands_change_the_world_once_the_stage_is_done() {
    let mut world = World::new();
    let healthy = world.spawn((Health(10),));
    let doomed = world.spawn((Health(0),));
    let (mut schedule, stage) = one_stage();
    schedule.add_system(
        &mut world,
        stage,
        "test.commands",
        move |healths: Query<(Entity, &Health)>, mut commands: Commands| {
            for (entity, health) in healths.iter() {
                if health.0 == 0 {
                    commands.despawn(entity);
                } else {
                    commands.insert(entity, Frozen);
                    commands.remove::<Health>(entity);
                }
            }
            commands.spawn((Team(7),));
            // Nothing changed yet: the system still sees what it started with.
            assert_eq!(healths.iter().count(), 2);
        },
    );
    run_once(&mut schedule, &mut world);

    assert!(!world.is_alive(doomed));
    assert!(world.get::<Frozen>(healthy).is_some());
    assert!(world.get::<Health>(healthy).is_none());
    let mut teams = QueryState::<&Team>::new(&mut world);
    assert_eq!(
        teams.iter(&world).map(|team| team.0).collect::<Vec<_>>(),
        [7]
    );
}

#[test]
fn commands_on_entities_no_longer_alive_do_nothing() {
    let mut world = World::new();
    let target = world.spawn((Health(1),));
    let (mut schedule, stage) = one_stage();
    schedule.add_system(
        &mut world,
        stage,
        "test.commands",
        move |mut commands: Commands| {
            commands.despawn(target);
            commands.despawn(target);
            commands.insert(target, Frozen);
            commands.remove::<Health>(target);
        },
    );
    run_once(&mut schedule, &mut world);
    assert!(world.is_empty());
}

#[test]
fn custom_commands_get_the_world() {
    let mut world = World::new();
    let parent = world.spawn((Team(0),));
    let (mut schedule, stage) = one_stage();
    schedule.add_system(
        &mut world,
        stage,
        "test.commands",
        move |mut commands: Commands| {
            commands.add(move |world| {
                let child = world.spawn((Health(5),));
                world.insert(parent, Team(1)).expect("the parent is alive");
                world.despawn(child).expect("just spawned");
            });
        },
    );
    run_once(&mut schedule, &mut world);
    assert_eq!(world.get::<Team>(parent).map(|team| team.0), Some(1));
    assert_eq!(world.len(), 1);
}

#[test]
fn commands_apply_in_plan_order_whatever_the_threads() {
    // Two systems that do not conflict, so they may run in parallel: their spawns still apply in the order the
    // systems were added, so the entities get the same handles at every run.
    let reference = spawned_teams();
    for _ in 0..scaled(20, 2) {
        assert_eq!(spawned_teams(), reference);
    }
    let first_half = &reference[..SPAWN_COUNT];
    assert!(first_half.iter().all(|&(_, team)| team == 1));
}

/// The entities two parallel systems spawn in one run, with their team, sorted by handle.
fn spawned_teams() -> Vec<(Entity, u8)> {
    let mut world = World::new();
    let (mut schedule, stage) = one_stage();
    for team in [1, 2] {
        schedule.add_system(
            &mut world,
            stage,
            "test.spawn",
            move |mut commands: Commands| {
                for _ in 0..SPAWN_COUNT {
                    commands.spawn((Team(team),));
                }
            },
        );
    }
    run_once(&mut schedule, &mut world);
    let mut teams = QueryState::<(Entity, &Team)>::new(&mut world);
    let mut spawned: Vec<(Entity, u8)> = teams
        .iter(&world)
        .map(|(entity, team)| (entity, team.0))
        .collect();
    spawned.sort_unstable_by_key(|&(entity, _)| entity);
    spawned
}
