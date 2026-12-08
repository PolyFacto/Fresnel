//! The clocks systems read: [`SimulationTime`] in the simulation, [`FrameTime`] in the presentation.

use fresnel_ecs::{Resource, World};

/// The simulation's clock, a resource: the tick running, and the fixed duration of a tick.
///
/// Simulation systems take their time from here, never from the wall clock (`docs/process/coding-conventions.md`):
/// a tick lasts [`step_secs`](Self::step_secs) whatever the frame rate. The [`App`](crate::App) sets it before
/// each tick; systems read it with `Res<SimulationTime>`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimulationTime {
    tick: u64,
    step_secs: f32,
}

impl Resource for SimulationTime {}

impl SimulationTime {
    pub(crate) fn new(tick: u64, step_secs: f32) -> Self {
        Self { tick, step_secs }
    }

    /// The number of the tick running: 0 for the first tick of the app.
    #[must_use]
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Duration of a tick, in seconds.
    #[must_use]
    pub fn step_secs(&self) -> f32 {
        self.step_secs
    }
}

/// The presentation's clock, a resource: where the frame stands between two simulation ticks, and how long the
/// frame lasted.
///
/// The [`App`](crate::App) sets it before running the presentation; presentation systems read it with
/// `Res<FrameTime>`. Simulation systems never read it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameTime {
    interpolation: f32,
    frame_secs: f32,
}

impl Resource for FrameTime {}

impl FrameTime {
    pub(crate) fn new(interpolation: f32, frame_secs: f32) -> Self {
        Self {
            interpolation,
            frame_secs,
        }
    }

    /// How far real time stands between the last simulated tick and the next one, in `[0, 1)`. To draw a value
    /// that moves smoothly at any frame rate, keep its state at the previous tick and draw
    /// `previous + (current - previous) × interpolation`.
    #[must_use]
    pub fn interpolation(&self) -> f32 {
        self.interpolation
    }

    /// Real duration of the frame, in seconds, for purely cosmetic effects. Anything that changes the game
    /// state belongs to the simulation.
    #[must_use]
    pub fn frame_secs(&self) -> f32 {
        self.frame_secs
    }
}

/// Sets the resource `R` of `world` to `value`, reusing its storage when the world already holds one: no
/// allocation per tick or frame.
pub(crate) fn set_resource<R: Resource>(world: &mut World, value: R) {
    match world.resource_mut::<R>() {
        Some(resource) => *resource = value,
        None => {
            world.insert_resource(value);
        }
    }
}
