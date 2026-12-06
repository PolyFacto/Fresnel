//! Tests of the schedules: the order of the systems that conflict, the parallelism of those that
//! do not, exclusive systems, and panics.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fresnel_ecs::{Component, Entity, Jobs, Query, Res, ResMut, Resource, Schedule, World};
use fresnel_jobs::{JobConfig, JobSystem};

#[derive(Debug, PartialEq)]
struct Position(i32);
impl Component for Position {}

#[derive(Debug, PartialEq)]
struct Velocity(i32);
impl Component for Velocity {}

#[derive(Debug, PartialEq)]
struct Health(i32);
impl Component for Health {}

#[derive(Debug, PartialEq)]
struct Gravity(i32);
impl Resource for Gravity {}

#[derive(Debug, PartialEq)]
struct Ticks(u32);
impl Resource for Ticks {}

/// How long a test waits for two systems to meet before deciding they do not run in parallel.
const MEETING_TIMEOUT: Duration = Duration::from_secs(10);

/// Starts a job system with one worker, so that two jobs can run at the same time: one on the
/// worker and one on the thread that waits for the scope.
fn job_system() -> JobSystem {
    JobSystem::new(JobConfig { worker_count: 1 }).expect("the worker thread starts")
}

fn apply_gravity(mut query: Query<&mut Velocity>, gravity: Res<Gravity>) {
    for velocity in &mut query {
        velocity.0 -= gravity.0;
    }
}

fn apply_velocity(mut query: Query<(&mut Position, &Velocity)>) {
    for (position, velocity) in &mut query {
        position.0 += velocity.0;
    }
}

fn count_ticks(mut ticks: ResMut<Ticks>) {
    ticks.0 += 1;
}

#[test]
fn systems_change_the_world_one_tick_at_a_time() {
    let jobs = job_system();
    let mut world = World::new();
    world.insert_resource(Gravity(1));
    world.insert_resource(Ticks(0));
    let ball = world.spawn((Position(100), Velocity(0)));
    let wall = world.spawn(Position(0));

    let mut schedule = Schedule::new();
    schedule
        .add_system(apply_gravity)
        .add_system(apply_velocity)
        .add_system(count_ticks);
    assert_eq!(schedule.len(), 3);

    for _ in 0..3 {
        schedule.run(&mut world, &jobs);
    }

    // The velocity goes -1, -2, -3: the position falls by 6.
    assert_eq!(world.get::<Position>(ball), Some(&Position(94)));
    assert_eq!(world.get::<Velocity>(ball), Some(&Velocity(-3)));
    assert_eq!(world.get::<Position>(wall), Some(&Position(0)));
    assert_eq!(world.resource::<Ticks>(), Some(&Ticks(3)));
}

#[test]
fn systems_that_conflict_run_in_the_order_they_were_added() {
    let jobs = job_system();
    let mut world = World::new();
    world.insert_resource(Gravity(1));
    let ball = world.spawn((Position(0), Velocity(0)));

    // Added in the other order, the velocity is applied before gravity changes it.
    let mut schedule = Schedule::new();
    schedule
        .add_system(apply_velocity)
        .add_system(apply_gravity);
    schedule.run(&mut world, &jobs);
    schedule.run(&mut world, &jobs);

    assert_eq!(world.get::<Position>(ball), Some(&Position(-1)));
    assert_eq!(world.get::<Velocity>(ball), Some(&Velocity(-2)));
}

#[test]
fn many_systems_writing_the_same_data_keep_their_order() {
    let jobs = job_system();
    let mut world = World::new();
    world.insert_resource(Ticks(0));
    let entity = world.spawn(Health(0));
    let order = Arc::new(Mutex::new(Vec::new()));

    let mut schedule = Schedule::new();
    for step in 0..8 {
        let order = Arc::clone(&order);
        schedule.add_system(move |mut query: Query<&mut Health>| {
            for health in &mut query {
                health.0 = health.0 * 10 + step;
            }
            order.lock().unwrap().push(step);
        });
        // A system that conflicts with none of them, to give the job system other work.
        schedule.add_system(count_ticks);
    }
    schedule.run(&mut world, &jobs);

    assert_eq!(world.get::<Health>(entity), Some(&Health(1_234_567)));
    assert_eq!(*order.lock().unwrap(), (0..8).collect::<Vec<_>>());
    assert_eq!(world.resource::<Ticks>(), Some(&Ticks(8)));
}

/// Waits until `count` systems have arrived at `arrived`, and returns whether they all did before
/// the timeout.
fn meet(arrived: &AtomicUsize, count: usize) -> bool {
    arrived.fetch_add(1, Ordering::SeqCst);
    let start = Instant::now();
    while arrived.load(Ordering::SeqCst) < count {
        if start.elapsed() > MEETING_TIMEOUT {
            return false;
        }
        std::thread::yield_now();
    }
    true
}

#[test]
fn systems_that_do_not_conflict_run_in_parallel() {
    let jobs = job_system();
    let mut world = World::new();
    world.insert_resource(Ticks(0));
    world.spawn((Position(0), Velocity(0), Health(0)));
    let arrived = Arc::new(AtomicUsize::new(0));
    let met = Arc::new(AtomicUsize::new(0));

    // The two systems only both finish if they run at the same time.
    let mut schedule = Schedule::new();
    {
        let (arrived, met) = (Arc::clone(&arrived), Arc::clone(&met));
        schedule.add_system(move |mut query: Query<(&mut Position, &Velocity)>| {
            for (position, velocity) in &mut query {
                position.0 += velocity.0;
            }
            if meet(&arrived, 2) {
                met.fetch_add(1, Ordering::SeqCst);
            }
        });
    }
    {
        let (arrived, met) = (Arc::clone(&arrived), Arc::clone(&met));
        schedule.add_system(move |mut query: Query<(&mut Health, &Velocity)>| {
            for (health, _) in &mut query {
                health.0 += 1;
            }
            if meet(&arrived, 2) {
                met.fetch_add(1, Ordering::SeqCst);
            }
        });
    }
    schedule.run(&mut world, &jobs);

    assert_eq!(met.load(Ordering::SeqCst), 2);
}

#[test]
fn a_system_spreads_its_work_over_the_jobs_of_the_schedule() {
    let jobs = job_system();
    let mut world = World::new();
    for _ in 0..2 {
        world.spawn(Position(0));
    }
    let arrived = Arc::new(AtomicUsize::new(0));
    let met = Arc::new(AtomicUsize::new(0));

    // Each entity is moved by its own job: both jobs only finish if they run at the same time.
    let mut schedule = Schedule::new();
    {
        let (arrived, met) = (Arc::clone(&arrived), Arc::clone(&met));
        schedule.add_system(move |mut query: Query<&mut Position>, jobs: Jobs| {
            let (arrived, met) = (&*arrived, &*met);
            jobs.scope(|s| {
                for position in &mut query {
                    s.spawn(move || {
                        position.0 += 1;
                        if meet(arrived, 2) {
                            met.fetch_add(1, Ordering::SeqCst);
                        }
                    });
                }
            });
        });
    }
    // The job system is no data of the world: a system that only uses it conflicts with none.
    schedule.add_system(|_jobs: Jobs| {});
    schedule.run(&mut world, &jobs);

    assert_eq!(met.load(Ordering::SeqCst), 2);
    assert!(world.query::<&Position>().all(|position| position.0 == 1));
}

fn spawn_ball(world: &mut World) {
    world.spawn((Position(10), Velocity(0)));
}

fn despawn_fallen(world: &mut World) {
    let fallen: Vec<Entity> = world
        .query::<(Entity, &Position)>()
        .filter(|(_, position)| position.0 <= 0)
        .map(|(entity, _)| entity)
        .collect();
    for entity in fallen {
        world.despawn(entity);
    }
}

#[test]
fn exclusive_systems_run_alone_between_the_others() {
    let jobs = job_system();
    let mut world = World::new();
    world.insert_resource(Gravity(1));

    let mut schedule = Schedule::new();
    schedule
        .add_system(spawn_ball)
        .add_system(apply_gravity)
        .add_system(apply_velocity)
        .add_system(despawn_fallen);

    // Each ball falls by 1, 3, 6, 10: it reaches the ground at its fourth tick.
    for _ in 0..3 {
        schedule.run(&mut world, &jobs);
    }
    assert_eq!(world.len(), 3);
    schedule.run(&mut world, &jobs);
    assert_eq!(world.len(), 3);
    let mut positions: Vec<i32> = world
        .query::<&Position>()
        .map(|position| position.0)
        .collect();
    positions.sort_unstable();
    assert_eq!(positions, vec![4, 7, 9]);
}

#[test]
fn systems_can_be_added_between_runs() {
    let jobs = job_system();
    let mut world = World::new();
    world.insert_resource(Ticks(0));

    let mut schedule = Schedule::new();
    assert!(schedule.is_empty());
    schedule.run(&mut world, &jobs);
    schedule.add_system(count_ticks);
    schedule.run(&mut world, &jobs);
    schedule.add_system(count_ticks);
    schedule.run(&mut world, &jobs);

    assert_eq!(world.resource::<Ticks>(), Some(&Ticks(3)));
}

#[test]
#[should_panic(expected = "both reads and writes")]
fn a_system_cannot_read_and_write_the_same_component() {
    fn conflicting(_moving: Query<&mut Position>, _all: Query<&Position>) {}
    Schedule::new().add_system(conflicting);
}

#[test]
#[should_panic(expected = "writes `schedule::Ticks` twice")]
fn a_system_cannot_write_a_resource_twice() {
    fn conflicting(_first: ResMut<Ticks>, _second: ResMut<Ticks>) {}
    Schedule::new().add_system(conflicting);
}

#[test]
#[should_panic(expected = "at most once")]
fn a_query_of_a_system_cannot_name_a_component_twice() {
    fn conflicting(_query: Query<(&Position, &Position)>) {}
    Schedule::new().add_system(conflicting);
}

#[test]
#[should_panic(expected = "needs the resource")]
fn a_missing_resource_panics() {
    let jobs = job_system();
    let mut schedule = Schedule::new();
    schedule.add_system(count_ticks);
    schedule.run(&mut World::new(), &jobs);
}

#[test]
fn a_panic_of_a_system_reaches_the_caller_and_the_schedule_still_runs() {
    let jobs = job_system();
    let mut world = World::new();
    world.insert_resource(Ticks(0));
    let entity = world.spawn(Health(0));

    let mut schedule = Schedule::new();
    schedule.add_system(|mut query: Query<&mut Health>| {
        for health in &mut query {
            health.0 += 1;
            assert!(health.0 != 1, "the first run panics");
        }
    });
    schedule.add_system(count_ticks);

    let result = catch_unwind(AssertUnwindSafe(|| schedule.run(&mut world, &jobs)));
    assert!(result.is_err());
    schedule.run(&mut world, &jobs);

    assert_eq!(world.get::<Health>(entity), Some(&Health(2)));
    assert_eq!(world.resource::<Ticks>(), Some(&Ticks(2)));
}
