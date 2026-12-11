//! The schedule: which systems may run at the same time, ordering constraints, stages and their errors.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use fresnel_ecs::{
    Commands, Entity, Error, Query, Res, ResMut, Resource, Schedule, SystemId, World,
};
use fresnel_jobs::JobSystem;

use crate::common::{Health, Position, Team, pool, position, scaled};

/// Worker counts the schedule tests run on: one worker runs every system itself, four share them.
const WORKER_COUNTS: [usize; 2] = [1, 4];
/// Runs of the schedule per test and pool.
const RUN_COUNT: usize = scaled(200, 3);
/// Entities the systems of the conflict test work on.
const ENTITY_COUNT: usize = scaled(500, 10);

/// A resource systems read and write.
#[derive(Debug, Default, PartialEq, Eq)]
struct Clock(usize);
impl Resource for Clock {}

/// A resource that records the order systems ran in.
#[derive(Debug, Default)]
struct Log(Vec<&'static str>);
impl Resource for Log {}

/// A resource no world of the tests holds.
struct Missing;
impl Resource for Missing {}

/// Calls `test` with a pool of each size of [`WORKER_COUNTS`].
fn for_each_pool(test: impl Fn(&JobSystem)) {
    for worker_count in WORKER_COUNTS {
        test(&pool(worker_count));
    }
}

/// Which systems are running, to catch two conflicting systems running at the same time.
///
/// A system marks itself running, then looks at the systems it conflicts with. All accesses are sequentially
/// consistent: if two conflicting systems overlap, at least one of them sees the other running.
struct Overlaps {
    is_running: Vec<AtomicBool>,
    /// For each system, the systems it conflicts with, as the test declares them.
    conflicts: Vec<Vec<usize>>,
    has_overlapped: AtomicBool,
}

impl Overlaps {
    fn new(system_count: usize, conflicting_pairs: &[(usize, usize)]) -> Self {
        let mut conflicts = vec![Vec::new(); system_count];
        for &(a, b) in conflicting_pairs {
            conflicts[a].push(b);
            conflicts[b].push(a);
        }
        Self {
            is_running: (0..system_count).map(|_| AtomicBool::new(false)).collect(),
            conflicts,
            has_overlapped: AtomicBool::new(false),
        }
    }

    /// Runs `body` as system `system`, noting an overlap if a system it conflicts with is running.
    fn run(&self, system: usize, body: impl FnOnce()) {
        self.is_running[system].store(true, Ordering::SeqCst);
        if self.conflicts[system]
            .iter()
            .any(|&other| self.is_running[other].load(Ordering::SeqCst))
        {
            self.has_overlapped.store(true, Ordering::SeqCst);
        }
        body();
        self.is_running[system].store(false, Ordering::SeqCst);
    }
}

#[test]
fn conflicting_systems_never_run_at_the_same_time() {
    // System: reads / writes.
    // 0: - / Health. 1: Health / -. 2: Health, Clock / -. 3: - / Position.
    // 4: Position / Team. 5: - / Clock. 6: Team, Clock / -. 7: nothing (commands, entities).
    const SYSTEM_COUNT: usize = 8;
    const CONFLICTS: [(usize, usize); 6] = [(0, 1), (0, 2), (3, 4), (4, 6), (2, 5), (5, 6)];
    for_each_pool(|jobs| {
        let overlaps = Arc::new(Overlaps::new(SYSTEM_COUNT, &CONFLICTS));
        let mut world = World::new();
        world.insert_resource(Clock(0));
        for _ in 0..ENTITY_COUNT {
            world.spawn((Health(0), position(0.0), Team(0)));
        }
        let mut schedule = Schedule::new();
        let stage = schedule.add_stage("test.stage");
        let o = Arc::clone(&overlaps);
        schedule.add_system(
            &mut world,
            stage,
            "test.0",
            move |mut q: Query<&mut Health>| {
                o.run(0, || q.iter_mut().for_each(|health| health.0 += 1));
            },
        );
        let o = Arc::clone(&overlaps);
        schedule.add_system(&mut world, stage, "test.1", move |q: Query<&Health>| {
            o.run(1, || {
                assert!(q.iter().map(|health| health.0).sum::<u32>() > 0)
            });
        });
        let o = Arc::clone(&overlaps);
        schedule.add_system(
            &mut world,
            stage,
            "test.2",
            move |q: Query<&Health>, clock: Res<Clock>| {
                o.run(2, || {
                    assert!(q.iter().all(|health| health.0 as usize > clock.0))
                });
            },
        );
        let o = Arc::clone(&overlaps);
        schedule.add_system(
            &mut world,
            stage,
            "test.3",
            move |mut q: Query<&mut Position>| {
                o.run(3, || q.iter_mut().for_each(|position| position.x_m += 1.0));
            },
        );
        let o = Arc::clone(&overlaps);
        schedule.add_system(
            &mut world,
            stage,
            "test.4",
            move |mut q: Query<(&Position, &mut Team)>| {
                o.run(4, || {
                    q.iter_mut()
                        .for_each(|(position, team)| team.0 = position.x_m as u8);
                });
            },
        );
        let o = Arc::clone(&overlaps);
        schedule.add_system(
            &mut world,
            stage,
            "test.5",
            move |mut clock: ResMut<Clock>| {
                o.run(5, || clock.0 += 1);
            },
        );
        let o = Arc::clone(&overlaps);
        schedule.add_system(
            &mut world,
            stage,
            "test.6",
            move |q: Query<&Team>, clock: Res<Clock>| {
                o.run(6, || {
                    assert!(q.iter().all(|team| usize::from(team.0) == clock.0))
                });
            },
        );
        let o = Arc::clone(&overlaps);
        schedule.add_system(
            &mut world,
            stage,
            "test.7",
            move |q: Query<Entity>, _: Commands| {
                o.run(7, || assert_eq!(q.iter().count(), ENTITY_COUNT));
            },
        );

        for _ in 0..RUN_COUNT {
            schedule
                .run(&mut world, jobs)
                .expect("the world holds every resource");
        }
        assert!(!overlaps.has_overlapped.load(Ordering::SeqCst));
        assert_eq!(world.resource::<Clock>(), Some(&Clock(RUN_COUNT)));
    });
}

/// Records the rank at which each system finished, to check ordering constraints.
struct Finishes {
    rank: Vec<AtomicUsize>,
    next_rank: AtomicUsize,
}

impl Finishes {
    fn new(system_count: usize) -> Self {
        Self {
            rank: (0..system_count).map(|_| AtomicUsize::new(0)).collect(),
            next_rank: AtomicUsize::new(1),
        }
    }

    fn finish(&self, system: usize) {
        let rank = self.next_rank.fetch_add(1, Ordering::SeqCst);
        self.rank[system].store(rank, Ordering::SeqCst);
    }

    fn rank(&self, system: usize) -> usize {
        self.rank[system].load(Ordering::SeqCst)
    }
}

#[test]
fn ordering_constraints_hold_between_systems_that_do_not_conflict() {
    const SYSTEM_COUNT: usize = 6;
    // (first, then), by rank of addition: a chain against the order of addition, and a separate pair.
    const CONSTRAINTS: [(usize, usize); 3] = [(3, 1), (1, 0), (5, 4)];
    for_each_pool(|jobs| {
        let mut world = World::new();
        let mut schedule = Schedule::new();
        let stage = schedule.add_stage("test.stage");
        let finishes = Arc::new(Finishes::new(SYSTEM_COUNT));
        let ids: Vec<SystemId> = (0..SYSTEM_COUNT)
            .map(|system| {
                let finishes = Arc::clone(&finishes);
                schedule.add_system(&mut world, stage, "test.system", move || {
                    finishes.finish(system);
                })
            })
            .collect();
        for (first, then) in CONSTRAINTS {
            schedule.order(ids[first], ids[then]).expect("no cycle");
        }
        for _ in 0..RUN_COUNT {
            finishes.next_rank.store(1, Ordering::SeqCst);
            schedule.run(&mut world, jobs).expect("no resource needed");
            for (first, then) in CONSTRAINTS {
                assert!(finishes.rank(first) < finishes.rank(then));
            }
        }
    });
}

/// A system that appends `name` to the [`Log`].
fn logging(name: &'static str) -> impl FnMut(ResMut<Log>) + Send + 'static {
    move |mut log: ResMut<Log>| log.0.push(name)
}

/// The log after one run of `schedule` on a world whose log is empty.
fn log_of_one_run(schedule: &mut Schedule, world: &mut World) -> Vec<&'static str> {
    world.insert_resource(Log::default());
    schedule
        .run(world, &pool(4))
        .expect("the world holds the log");
    world.remove_resource::<Log>().expect("inserted above").0
}

#[test]
fn conflicting_systems_run_in_the_order_they_were_added_unless_constrained() {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    let stage = schedule.add_stage("test.stage");
    let first = schedule.add_system(&mut world, stage, "test.a", logging("a"));
    schedule.add_system(&mut world, stage, "test.b", logging("b"));
    let last = schedule.add_system(&mut world, stage, "test.c", logging("c"));
    assert_eq!(log_of_one_run(&mut schedule, &mut world), ["a", "b", "c"]);

    // `c` must now run before `a`; `b` and `c` keep the order they were added in.
    schedule.order(last, first).expect("no cycle");
    assert_eq!(log_of_one_run(&mut schedule, &mut world), ["b", "c", "a"]);
}

#[test]
fn ordering_cycles_are_rejected_and_leave_the_schedule_unchanged() {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    let stage = schedule.add_stage("test.stage");
    let a = schedule.add_system(&mut world, stage, "test.a", logging("a"));
    let b = schedule.add_system(&mut world, stage, "test.b", logging("b"));
    let c = schedule.add_system(&mut world, stage, "test.c", logging("c"));
    schedule.order(c, b).expect("no cycle");
    schedule.order(b, a).expect("no cycle");

    for (first, then) in [(a, c), (a, b), (b, b)] {
        let error = schedule
            .order(first, then)
            .expect_err("then already runs before first");
        assert!(matches!(error, Error::OrderCycle { .. }), "{error}");
    }
    assert_eq!(
        schedule.order(a, c).unwrap_err(),
        Error::OrderCycle {
            first: "test.a",
            then: "test.c"
        }
    );
    assert_eq!(log_of_one_run(&mut schedule, &mut world), ["c", "b", "a"]);
}

#[test]
fn ordering_systems_of_different_stages_is_rejected() {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    let early = schedule.add_stage("test.early");
    let late = schedule.add_stage("test.late");
    let a = schedule.add_system(&mut world, early, "test.a", logging("a"));
    let b = schedule.add_system(&mut world, late, "test.b", logging("b"));
    assert_eq!(
        schedule.order(b, a),
        Err(Error::OrderAcrossStages {
            first: "test.b",
            then: "test.a"
        })
    );
    // Stages run in the order they were added.
    assert_eq!(log_of_one_run(&mut schedule, &mut world), ["a", "b"]);
}

#[test]
fn a_stage_sees_the_commands_of_the_stages_before_it() {
    for_each_pool(|jobs| {
        let mut world = World::new();
        let mut schedule = Schedule::new();
        let spawning = schedule.add_stage("test.spawning");
        let counting = schedule.add_stage("test.counting");
        schedule.add_system(
            &mut world,
            spawning,
            "test.spawn",
            |mut commands: Commands| {
                commands.spawn((Health(1),));
            },
        );
        // Same stage as the spawn: does not see it yet.
        schedule.add_system(
            &mut world,
            spawning,
            "test.count_before",
            |healths: Query<&Health>, mut clock: ResMut<Clock>| {
                clock.0 = healths.iter().count();
            },
        );
        schedule.add_system(
            &mut world,
            counting,
            "test.count_after",
            |healths: Query<&Health>, clock: Res<Clock>| {
                assert_eq!(healths.iter().count(), clock.0 + 1);
            },
        );
        world.insert_resource(Clock(0));
        for run in 0..RUN_COUNT {
            schedule
                .run(&mut world, jobs)
                .expect("the world holds the clock");
            assert_eq!(world.resource::<Clock>(), Some(&Clock(run)));
        }
        assert_eq!(world.len(), RUN_COUNT);
    });
}

#[test]
fn exclusive_systems_run_after_their_stage_s_systems_and_commands() {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    let stage = schedule.add_stage("test.stage");
    let later = schedule.add_stage("test.later");
    schedule.add_exclusive_system(stage, "test.first", |world: &mut World, _: &JobSystem| {
        assert_eq!(world.len(), 1, "the stage's commands applied");
        world.spawn((Health(1),));
        world.resource_mut::<Log>().expect("a log").0.push("first");
    });
    schedule.add_exclusive_system(stage, "test.second", |world: &mut World, _: &JobSystem| {
        world.resource_mut::<Log>().expect("a log").0.push("second");
    });
    schedule.add_system(
        &mut world,
        stage,
        "test.parallel",
        |mut log: ResMut<Log>, mut commands: Commands| {
            log.0.push("parallel");
            commands.spawn((Health(2),));
        },
    );
    schedule.add_system(&mut world, later, "test.later", logging("later"));
    assert_eq!(
        log_of_one_run(&mut schedule, &mut world),
        ["parallel", "first", "second", "later"]
    );
    assert_eq!(world.len(), 2);
}

#[test]
fn a_missing_resource_stops_the_run_at_its_stage() {
    let jobs = pool(2);
    let mut world = World::new();
    world.insert_resource(Clock(0));
    let mut schedule = Schedule::new();
    let early = schedule.add_stage("test.early");
    let late = schedule.add_stage("test.late");
    schedule.add_system(
        &mut world,
        early,
        "test.tick",
        |mut clock: ResMut<Clock>| {
            clock.0 += 1;
        },
    );
    schedule.add_system(&mut world, late, "test.needs", |_: Res<Missing>| {});

    let error = schedule.run(&mut world, &jobs).unwrap_err();
    assert!(
        matches!(error, Error::MissingResource { system: "test.needs", resource } if resource.ends_with("Missing")),
        "{error}"
    );
    assert_eq!(
        world.resource::<Clock>(),
        Some(&Clock(1)),
        "the early stage ran"
    );

    world.insert_resource(Missing);
    schedule
        .run(&mut world, &jobs)
        .expect("the world holds every resource now");
    assert_eq!(world.resource::<Clock>(), Some(&Clock(2)));
}

#[test]
fn systems_can_run_parallel_loops() {
    for_each_pool(|jobs| {
        let mut world = World::new();
        for _ in 0..ENTITY_COUNT {
            world.spawn((Health(1),));
        }
        let mut schedule = Schedule::new();
        let stage = schedule.add_stage("test.stage");
        schedule.add_system(
            &mut world,
            stage,
            "test.parallel",
            |mut healths: Query<&mut Health>, jobs: &JobSystem| {
                healths.par_for_each_mut(jobs, 7, |health| health.0 *= 3);
            },
        );
        schedule.run(&mut world, jobs).expect("no resource needed");
        let mut check = fresnel_ecs::QueryState::<&Health>::new(&mut world);
        assert!(check.iter(&world).all(|health| health.0 == 3));
    });
}

#[test]
#[should_panic(expected = "system test.aliasing has two parameters that use")]
fn conflicting_parameters_of_one_system_are_rejected() {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    let stage = schedule.add_stage("test.stage");
    schedule.add_system(
        &mut world,
        stage,
        "test.aliasing",
        |_: Query<&mut Health>, _: Query<&Health>| {},
    );
}

#[test]
#[should_panic(expected = "system test.aliasing has two parameters that use")]
fn conflicting_resource_parameters_of_one_system_are_rejected() {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    let stage = schedule.add_stage("test.stage");
    schedule.add_system(
        &mut world,
        stage,
        "test.aliasing",
        |_: Res<Clock>, _: ResMut<Clock>| {},
    );
}

#[test]
fn parameters_that_only_read_the_same_data_are_accepted() {
    let mut world = World::new();
    world.insert_resource(Clock(2));
    world.spawn((Health(3),));
    let mut schedule = Schedule::new();
    let stage = schedule.add_stage("test.stage");
    schedule.add_system(
        &mut world,
        stage,
        "test.readers",
        |a: Query<&Health>, b: Query<&Health>, c: Res<Clock>, d: Res<Clock>| {
            assert_eq!(a.iter().count(), b.iter().count());
            assert_eq!(c.0, d.0);
        },
    );
    schedule
        .run(&mut world, &pool(1))
        .expect("the world holds the clock");
}

#[test]
#[should_panic(expected = "run on the world they were added for")]
fn running_a_schedule_on_another_world_panics() {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    let stage = schedule.add_stage("test.stage");
    schedule.add_system(&mut world, stage, "test.system", || {});
    let _ = schedule.run(&mut World::new(), &pool(1));
}
