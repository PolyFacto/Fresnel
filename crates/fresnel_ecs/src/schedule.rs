//! The schedule: stages of systems, run in parallel on the job system wherever their accesses allow.

mod plan;

use std::mem;
use std::sync::atomic::{AtomicU64, Ordering};

use fresnel_core::profile_scope;
use fresnel_jobs::{DependencyGraph, JobSystem, TaskId};

use crate::error::Error;
use crate::system::{FunctionSystem, System, SystemFunction};
use crate::world::{World, WorldId};

use plan::{plan, reaches};

/// The id the next schedule gets.
static NEXT_SCHEDULE_ID: AtomicU64 = AtomicU64::new(0);

/// Why a system is always added to a stage's graph: it is added without dependencies.
const NO_DEPENDENCY: &str = "a system is added without dependencies";

/// Identifies a schedule among those of the process, so that stage and system ids are only used with the
/// schedule that returned them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct ScheduleId(u64);

/// Identifies a stage within the [`Schedule`] that returned it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StageId {
    schedule: ScheduleId,
    index: usize,
}

/// Identifies a system within the [`Schedule`] that returned it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SystemId {
    stage: StageId,
    /// The system's rank among those added to its stage.
    index: usize,
}

/// Systems, grouped in stages, run on a world in parallel on the job system.
///
/// A [stage](Schedule::add_stage) runs its systems, then applies the [`Commands`](crate::Commands) they
/// recorded, then runs its [exclusive systems](Schedule::add_exclusive_system); stages run one after the other,
/// in the order they were added. Within a stage:
///
/// - two systems run at the same time only if neither writes what the other reads or writes (as their
///   [parameters](crate::SystemParam) say) and no ordering constraint links them;
/// - systems that conflict run in the order they were added, unless [`Schedule::order`] says otherwise: the
///   result does not depend on which thread runs what.
///
/// The schedule plans each stage once, on its first run after a change, and keeps the plan: a run allocates
/// nothing.
///
/// ```
/// use fresnel_ecs::{Component, Query, Res, Resource, Schedule, World};
/// use fresnel_jobs::JobSystem;
///
/// struct Position { x_m: f32 }
/// impl Component for Position {}
/// struct Velocity { x_m_per_s: f32 }
/// impl Component for Velocity {}
/// struct SimTime { dt_secs: f32 }
/// impl Resource for SimTime {}
///
/// fn steer(mut velocities: Query<&mut Velocity>) {
///     velocities.iter_mut().for_each(|velocity| velocity.x_m_per_s = 2.0);
/// }
///
/// fn movement(mut movers: Query<(&mut Position, &Velocity)>, time: Res<SimTime>) {
///     for (position, velocity) in movers.iter_mut() {
///         position.x_m += velocity.x_m_per_s * time.dt_secs;
///     }
/// }
///
/// let jobs = JobSystem::new()?;
/// let mut world = World::new();
/// world.insert_resource(SimTime { dt_secs: 0.5 });
/// let mover = world.spawn((Position { x_m: 0.0 }, Velocity { x_m_per_s: 0.0 }));
///
/// let mut schedule = Schedule::new();
/// let simulation = schedule.add_stage("simulation");
/// schedule.add_system(&mut world, simulation, "gameplay.steer", steer);
/// // Writes `Position` and reads `Velocity`, which `steer` writes: runs after it.
/// schedule.add_system(&mut world, simulation, "gameplay.movement", movement);
///
/// schedule.run(&mut world, &jobs)?;
/// assert_eq!(world.get::<Position>(mover).map(|position| position.x_m), Some(1.0));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct Schedule {
    id: ScheduleId,
    /// The world the systems were created for, once one was added.
    world: Option<WorldId>,
    stages: Vec<Stage>,
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            id: ScheduleId(NEXT_SCHEDULE_ID.fetch_add(1, Ordering::Relaxed)),
            world: None,
            stages: Vec::new(),
        }
    }
}

impl Schedule {
    /// A schedule without stages.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a stage, run after those added before it, and returns its id.
    ///
    /// `name` (by convention `area.what`, e.g. `"gameplay.simulation"`) names the stage's profiling zone.
    pub fn add_stage(&mut self, name: &'static str) -> StageId {
        let id = StageId {
            schedule: self.id,
            index: self.stages.len(),
        };
        self.stages.push(Stage::new(name));
        id
    }

    /// Adds `function` as a system of `stage`, for `world`, and returns its id.
    ///
    /// `name` (by convention `area.what`, e.g. `"gameplay.movement"`) names the system's profiling zone, and
    /// the system in errors.
    ///
    /// # Panics
    ///
    /// If `stage` comes from another schedule, if `world` is not the world of the systems already added, or if
    /// two parameters of `function` conflict (see [`SystemParam`](crate::SystemParam)).
    pub fn add_system<Marker: 'static>(
        &mut self,
        world: &mut World,
        stage: StageId,
        name: &'static str,
        function: impl SystemFunction<Marker>,
    ) -> SystemId {
        self.check_world(world);
        self.world = Some(world.id());
        let system = Box::new(FunctionSystem::new(name, function, world));
        SystemId {
            stage,
            index: self.stage_mut(stage).add(system),
        }
    }

    /// Adds `function` as an exclusive system of `stage`: it gets the whole world, mutably, so it may read and
    /// write anything (scripts, which reach any component, run so).
    ///
    /// The stage runs its exclusive systems one after the other, in the order they were added, after its other
    /// systems and their commands: nothing else runs meanwhile, so a stage holding one should hold little else.
    /// `name` names its profiling zone, as for [`Schedule::add_system`].
    ///
    /// # Panics
    ///
    /// If `stage` comes from another schedule.
    pub fn add_exclusive_system(
        &mut self,
        stage: StageId,
        name: &'static str,
        function: impl FnMut(&mut World, &JobSystem) + Send + 'static,
    ) {
        self.stage_mut(stage).exclusive.push(ExclusiveSystem {
            name,
            function: Box::new(function),
        });
    }

    /// Makes `first` run before `then`. Both must be systems of the same stage.
    ///
    /// # Errors
    ///
    /// - [`Error::OrderAcrossStages`] if they belong to different stages (stages already run in order);
    /// - [`Error::OrderCycle`] if `then` must already run before `first`, or both are the same system.
    ///
    /// The schedule is unchanged on error.
    ///
    /// # Panics
    ///
    /// If `first` or `then` comes from another schedule.
    pub fn order(&mut self, first: SystemId, then: SystemId) -> Result<(), Error> {
        let (first_name, then_name) = (self.system_name(first), self.system_name(then));
        if first.stage != then.stage {
            return Err(Error::OrderAcrossStages {
                first: first_name,
                then: then_name,
            });
        }
        self.stage_mut(first.stage)
            .order(first.index, then.index)
            .ok_or(Error::OrderCycle {
                first: first_name,
                then: then_name,
            })
    }

    /// Runs every stage once, in order, on `world`, using `jobs`.
    ///
    /// # Errors
    ///
    /// [`Error::MissingResource`] if a system of a stage needs a resource `world` does not hold. The stage
    /// does not run, nor do the stages after it; the stages before it have run.
    ///
    /// # Panics
    ///
    /// If `world` is not the world the systems were added for. If a system panics, the panic is resumed here,
    /// once the systems of its stage have finished or been skipped: the systems that had not started yet are
    /// skipped, as are the stages after it. The commands recorded before the panic stay queued, and apply at the
    /// end of the stage's next run.
    pub fn run(&mut self, world: &mut World, jobs: &JobSystem) -> Result<(), Error> {
        self.check_world(world);
        self.stages
            .iter_mut()
            .try_for_each(|stage| stage.run(world, jobs))
    }

    /// Panics if `world` is not the world of the systems added so far.
    fn check_world(&self, world: &World) {
        assert!(
            self.world.is_none_or(|id| id == world.id()),
            "a schedule's systems all run on the world they were added for"
        );
    }

    /// The stage `id`.
    ///
    /// # Panics
    ///
    /// If `id` comes from another schedule.
    fn stage_mut(&mut self, id: StageId) -> &mut Stage {
        assert!(
            id.schedule == self.id,
            "stage {id:?} comes from another schedule"
        );
        &mut self.stages[id.index]
    }

    /// The name of the system `id`.
    ///
    /// # Panics
    ///
    /// If `id` comes from another schedule.
    fn system_name(&mut self, id: SystemId) -> &'static str {
        self.stage_mut(id.stage).names[id.index]
    }
}

/// A system of a stage, and its rank among those added to the stage.
struct Slot {
    index: usize,
    system: Box<dyn System>,
}

/// The function of an exclusive system: the whole world, and the job system.
type ExclusiveFunction = Box<dyn FnMut(&mut World, &JobSystem) + Send>;

/// A system given the whole world ([`Schedule::add_exclusive_system`]).
struct ExclusiveSystem {
    name: &'static str,
    function: ExclusiveFunction,
}

/// Systems that run together, then apply their commands, then the exclusive systems, one after the other.
struct Stage {
    name: &'static str,
    /// The exclusive systems, in the order they were added.
    exclusive: Vec<ExclusiveSystem>,
    /// The systems, and the dependencies between them once planned.
    graph: DependencyGraph<Slot>,
    /// Whether `graph` holds the plan of the current systems and constraints: a run plans the stage first if
    /// not.
    is_planned: bool,
    /// The name of each system, by rank of addition.
    names: Vec<&'static str>,
    /// Pairs `(first, then)` of systems, by rank of addition, where `first` runs before `then`.
    constraints: Vec<(usize, usize)>,
}

impl Stage {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            exclusive: Vec::new(),
            graph: DependencyGraph::new(),
            is_planned: true,
            names: Vec::new(),
            constraints: Vec::new(),
        }
    }

    /// Adds `system`, and returns its rank of addition.
    fn add(&mut self, system: Box<dyn System>) -> usize {
        let index = self.names.len();
        self.names.push(system.name());
        self.graph
            .add(Slot { index, system }, &[])
            .expect(NO_DEPENDENCY);
        self.is_planned = false;
        index
    }

    /// Makes system `first` run before system `then` (by rank of addition), or returns `None` if that would
    /// form a cycle.
    fn order(&mut self, first: usize, then: usize) -> Option<()> {
        if first == then || reaches(&self.constraints, then, first) {
            return None;
        }
        self.constraints.push((first, then));
        self.is_planned = false;
        Some(())
    }

    /// Runs the systems on `world`, then applies their commands, then runs the exclusive systems.
    fn run(&mut self, world: &mut World, jobs: &JobSystem) -> Result<(), Error> {
        profile_scope!(self.name);
        self.plan();
        self.check_resources(world)?;
        let shared: &World = world;
        jobs.run_graph(&mut self.graph, |slot| {
            profile_scope!(slot.system.name());
            // SAFETY: the plan makes every system wait for the earlier systems it conflicts with, so no two
            // systems run at the same time if one writes what the other uses; a system's parameters reach
            // only what its access reports. `world` stays borrowed exclusively during the run: nothing outside
            // the systems reaches it. The schedule checked that the systems were created for this world.
            unsafe { slot.system.run(shared, jobs) };
        });
        {
            profile_scope!("ecs.commands");
            // In plan order, which does not depend on the threads.
            for slot in self.graph.iter_mut() {
                slot.system.apply(world);
            }
        }
        for system in &mut self.exclusive {
            profile_scope!(system.name);
            (system.function)(world, jobs);
        }
        Ok(())
    }

    /// Fails if a system needs a resource `world` does not hold.
    fn check_resources(&self, world: &World) -> Result<(), Error> {
        self.graph.iter().try_for_each(|slot| {
            slot.system
                .missing_resource(world)
                .map_or(Ok(()), |resource| {
                    Err(Error::MissingResource {
                        system: slot.system.name(),
                        resource: world.resources().name(resource),
                    })
                })
        })
    }

    /// Rebuilds the graph from the systems and constraints, if they changed since it was last built.
    fn plan(&mut self) {
        if self.is_planned {
            return;
        }
        let mut slots: Vec<Slot> = mem::take(&mut self.graph).into_values().collect();
        slots.sort_unstable_by_key(|slot| slot.index);
        let accesses: Vec<_> = slots.iter().map(|slot| slot.system.access()).collect();
        let planned = plan(&accesses, &self.constraints);
        let mut slots: Vec<Option<Slot>> = slots.into_iter().map(Some).collect();
        let mut ids: Vec<TaskId> = Vec::with_capacity(planned.len());
        for planned in planned {
            let slot = slots[planned.system]
                .take()
                .expect("a plan places each system once");
            let dependencies: Vec<TaskId> = planned
                .dependencies
                .iter()
                .map(|&position| ids[position])
                .collect();
            let id = self
                .graph
                .add(slot, &dependencies)
                .expect("a system depends only on systems placed before it");
            ids.push(id);
        }
        self.is_planned = true;
    }
}
