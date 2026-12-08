//! The simulation: its schedule, run one tick at a time.

use fresnel_core::{profile_count, profile_scope};
use fresnel_ecs::{Error, Schedule, World};
use fresnel_jobs::JobSystem;

use crate::time::{SimulationTime, set_resource};

/// Prepares a resource of the world for the tick about to run (given by number), before the systems run.
pub(crate) type TickHook = fn(&mut World, u64);

/// The simulation's schedule, the number of the next tick, and what prepares the world for each tick.
pub(crate) struct Simulation {
    schedule: Schedule,
    next_tick: u64,
    step_secs: f32,
    tick_hooks: Vec<TickHook>,
}

impl Simulation {
    pub(crate) fn new(step_secs: f32) -> Self {
        Self {
            schedule: Schedule::new(),
            next_tick: 0,
            step_secs,
            tick_hooks: Vec::new(),
        }
    }

    pub(crate) fn schedule_mut(&mut self) -> &mut Schedule {
        &mut self.schedule
    }

    /// The number of the next tick to run, which is also the number of ticks run so far.
    pub(crate) fn next_tick(&self) -> u64 {
        self.next_tick
    }

    /// Adds `hook`, run before each tick.
    pub(crate) fn add_tick_hook(&mut self, hook: TickHook) {
        self.tick_hooks.push(hook);
    }

    /// Runs one tick on `world`: sets [`SimulationTime`], runs the hooks, then the schedule.
    ///
    /// # Errors
    ///
    /// As [`Schedule::run`]. The tick does not count as run, and the next call runs it again.
    pub(crate) fn step(&mut self, world: &mut World, jobs: &JobSystem) -> Result<(), Error> {
        profile_scope!("app.tick");
        set_resource(world, SimulationTime::new(self.next_tick, self.step_secs));
        for hook in &self.tick_hooks {
            hook(world, self.next_tick);
        }
        self.schedule.run(world, jobs)?;
        self.next_tick += 1;
        profile_count!("app.ticks", 1);
        Ok(())
    }
}
