//! Schedules: the systems run together, one tick or one frame at a time, in parallel when they do
//! not conflict.

use std::sync::PoisonError;
use std::sync::atomic::{AtomicUsize, Ordering};

use fresnel_jobs::{JobSystem, Scope};

use crate::raw::access::Access;
use crate::raw::system::{IntoSystem, System, SystemKind};
use crate::world::World;

/// A list of systems, run together on a world.
///
/// A game has two schedules: the tick schedule, for the simulation, which runs once per fixed tick
/// (see [`TICK_RATE_HZ`](crate::TICK_RATE_HZ)), and the frame schedule, for the presentation, which
/// runs once per frame.
///
/// [`run`](Self::run) runs every system once:
///
/// - two systems conflict when one of them writes a component or a resource that the other reads
///   or writes. Systems that conflict run in the order they were added;
/// - the other systems run in parallel, on the job system: each system starts as soon as the
///   systems it conflicts with and that were added before it are done;
/// - an exclusive system, which takes `&mut World`, runs alone: every system added before it is
///   done when it starts, and every system added after it starts once it is done.
///
/// Unless a system panics, the result of a run therefore does not depend on which systems happen
/// to run at the same time.
///
/// ```
/// use fresnel_ecs::{Component, Query, Schedule, World};
/// use fresnel_jobs::{JobConfig, JobSystem};
///
/// struct Position(f32);
/// impl Component for Position {}
///
/// struct Velocity(f32);
/// impl Component for Velocity {}
///
/// fn apply_gravity(mut query: Query<&mut Velocity>) {
///     for velocity in &mut query {
///         velocity.0 -= 1.0;
///     }
/// }
///
/// fn apply_velocity(mut query: Query<(&mut Position, &Velocity)>) {
///     for (position, velocity) in &mut query {
///         position.0 += velocity.0;
///     }
/// }
///
/// let jobs = JobSystem::new(JobConfig::default())?;
/// let mut world = World::new();
/// let ball = world.spawn((Position(10.0), Velocity(0.0)));
///
/// let mut tick = Schedule::new();
/// tick.add_system(apply_gravity).add_system(apply_velocity);
/// tick.run(&mut world, &jobs);
///
/// assert_eq!(world.get::<Position>(ball).map(|position| position.0), Some(9.0));
/// # Ok::<(), std::io::Error>(())
/// ```
#[derive(Default)]
pub struct Schedule {
    systems: Vec<System>,
    /// The order of the systems, planned at the first run after a system was added.
    plan: Option<Plan>,
}

impl Schedule {
    /// Makes an empty schedule.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The number of systems of the schedule.
    #[must_use]
    pub fn len(&self) -> usize {
        self.systems.len()
    }

    /// Whether the schedule has no system.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.systems.is_empty()
    }

    /// Adds `system` after the systems already added, and returns the schedule, to add more.
    ///
    /// # Panics
    ///
    /// Panics if two parameters of `system` conflict: one of them writes a component or a
    /// resource that the other reads or writes, or a query names a component twice.
    pub fn add_system<Marker>(&mut self, system: impl IntoSystem<Marker>) -> &mut Self {
        self.systems.push(system.into_system());
        self.plan = None;
        self
    }

    /// Runs every system once on `world`, in parallel on `jobs` when they do not conflict.
    ///
    /// Each system shows up in Tracy as a zone named after it.
    ///
    /// # Panics
    ///
    /// Resumes the panic of a system, once the other jobs of the run are done: the systems that
    /// wait for it, directly or not, do not run, nor does any system from the next exclusive one
    /// on, while the others still do. If several systems panic, the panic of one of them is resumed.
    /// Panics if a system needs a resource that `world` does not hold.
    pub fn run(&mut self, world: &mut World, jobs: &JobSystem) {
        fresnel_profile::zone!("schedule");
        let plan = self.plan.get_or_insert_with(|| Plan::new(&self.systems));
        for step in &plan.steps {
            match step {
                Step::Exclusive(index) => {
                    let system = &mut self.systems[*index];
                    let SystemKind::Exclusive(function) = &mut system.kind else {
                        unreachable!("an exclusive step runs an exclusive system");
                    };
                    let _zone = fresnel_profile::zone_named(system.name);
                    let function = function.get_mut().unwrap_or_else(PoisonError::into_inner);
                    function(world);
                }
                Step::Parallel(segment) => segment.run(&self.systems, world, jobs),
            }
        }
    }
}

/// The order in which the systems of a schedule run.
struct Plan {
    steps: Vec<Step>,
}

/// A step of a plan.
enum Step {
    /// The exclusive system at this index.
    Exclusive(usize),
    /// Consecutive parallel systems, run together.
    Parallel(Segment),
}

impl Plan {
    fn new(systems: &[System]) -> Self {
        let mut steps = Vec::new();
        let mut start = 0;
        for (index, system) in systems.iter().enumerate() {
            if let SystemKind::Exclusive(_) = system.kind {
                if start < index {
                    steps.push(Step::Parallel(Segment::new(start, &systems[start..index])));
                }
                steps.push(Step::Exclusive(index));
                start = index + 1;
            }
        }
        if start < systems.len() {
            steps.push(Step::Parallel(Segment::new(start, &systems[start..])));
        }
        let plan = Self { steps };
        fresnel_log::debug!(
            "schedule planned: {} systems, {} of them exclusive, {} dependencies between the others",
            systems.len(),
            plan.exclusive_count(),
            plan.dependency_count()
        );
        plan
    }

    fn exclusive_count(&self) -> usize {
        self.steps
            .iter()
            .filter(|step| matches!(step, Step::Exclusive(_)))
            .count()
    }

    fn dependency_count(&self) -> usize {
        self.steps
            .iter()
            .map(|step| match step {
                Step::Exclusive(_) => 0,
                Step::Parallel(segment) => segment.dependency_counts.iter().sum(),
            })
            .sum()
    }
}

/// Consecutive parallel systems of a schedule, and the order between those that conflict.
///
/// Systems are named by their index in the segment.
struct Segment {
    /// The index in the schedule of the first system of the segment.
    start: usize,
    /// The systems that depend on no other: they start the run.
    roots: Vec<usize>,
    /// For each system, the systems that wait for it.
    dependents: Vec<Vec<usize>>,
    /// For each system, the number of systems it waits for.
    dependency_counts: Vec<usize>,
    /// For each system, the number of systems it still waits for during a run.
    remaining: Box<[AtomicUsize]>,
}

impl Segment {
    /// Plans `systems`, which are parallel and start at `start` in the schedule.
    fn new(start: usize, systems: &[System]) -> Self {
        let accesses: Vec<&Access> = systems
            .iter()
            .map(|system| match &system.kind {
                SystemKind::Parallel { access, .. } => access,
                SystemKind::Exclusive(_) => unreachable!("a segment holds parallel systems only"),
            })
            .collect();
        let mut dependents = vec![Vec::new(); systems.len()];
        let mut dependency_counts = vec![0; systems.len()];
        for (index, access) in accesses.iter().enumerate() {
            for (earlier, earlier_access) in accesses[..index].iter().enumerate() {
                if access.conflicts_with(earlier_access) {
                    dependents[earlier].push(index);
                    dependency_counts[index] += 1;
                }
            }
        }
        Self {
            start,
            roots: (0..systems.len())
                .filter(|&index| dependency_counts[index] == 0)
                .collect(),
            dependents,
            remaining: dependency_counts
                .iter()
                .map(|_| AtomicUsize::new(0))
                .collect(),
            dependency_counts,
        }
    }

    /// Runs the systems of the segment on `world`, in parallel on `jobs`.
    fn run(&self, systems: &[System], world: &mut World, jobs: &JobSystem) {
        for (remaining, &count) in self.remaining.iter().zip(&self.dependency_counts) {
            // Spawning the jobs below publishes the reset to the threads that run them.
            remaining.store(count, Ordering::Relaxed);
        }
        let run = SegmentRun {
            segment: self,
            systems: &systems[self.start..self.start + self.dependents.len()],
            world,
            jobs,
        };
        let run = &run;
        jobs.scope(|s| {
            for &root in &self.roots {
                s.spawn(move || run_system(s, run, root));
            }
        });
    }
}

/// What the jobs of a segment share while it runs.
struct SegmentRun<'a> {
    segment: &'a Segment,
    /// The systems of the segment.
    systems: &'a [System],
    /// The world, borrowed exclusively by [`Schedule::run`] for the whole run.
    world: &'a World,
    /// The job system the segment runs on, which the systems may spread their own work over.
    jobs: &'a JobSystem,
}

/// Runs the system `index` of a segment, then spawns the systems that only waited for it.
fn run_system<'scope>(s: &'scope Scope<'scope, '_>, run: &'scope SegmentRun<'_>, index: usize) {
    let system = &run.systems[index];
    let SystemKind::Parallel { function, .. } = &system.kind else {
        unreachable!("a segment holds parallel systems only");
    };
    {
        let _zone = fresnel_profile::zone_named(system.name);
        let mut function = function.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: the world is borrowed exclusively by `Schedule::run` for the whole run, so only
        // the systems of the segment use it, through their parameters. Every system of the
        // segment that conflicts with this one was added either before it, and then this one
        // waits for it, or after it, and then it waits for this one: no system that conflicts
        // with this one runs meanwhile. The jobs and the counters below order the systems: what
        // a system did happens before the systems that wait for it start.
        unsafe { function.run(run.world, run.jobs, system.name) };
    }
    for &dependent in &run.segment.dependents[index] {
        // The last system a dependent waits for spawns it. `AcqRel` orders what every system it
        // waited for did before it starts.
        if run.segment.remaining[dependent].fetch_sub(1, Ordering::AcqRel) == 1 {
            s.spawn(move || run_system(s, run, dependent));
        }
    }
}
