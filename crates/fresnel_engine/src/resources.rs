//! The resources the engine keeps in the world of the game: the actions, the time of the frame
//! and the request to exit.

use std::time::Duration;

use fresnel_ecs::Resource;
use fresnel_input::{ActionState, Input};
use fresnel_platform::Event;

/// The actions of the player: their state for the frame, for the presentation, and for the
/// tick, for the simulation.
///
/// The systems of the frame schedule read [`Actions::frame`], those of the tick schedule
/// [`Actions::tick`]: the game loop samples the actions once before each tick, so that a press
/// shorter than a tick is never lost (see `docs/engine/procedures/input.md`).
///
/// The game keeps the handles of its actions, declared in its setup, in a resource of its own:
///
/// ```
/// use fresnel_engine::prelude::*;
///
/// struct Controls {
///     movement: Axis2dAction,
/// }
/// impl Resource for Controls {}
///
/// fn walk(mut positions: Query<&mut Position>, actions: Res<Actions>, controls: Res<Controls>) {
///     let direction = actions.tick().axis_2d(controls.movement);
///     for position in &mut positions {
///         position.current += Vec3::new(direction.x, direction.y, 0.0) * TICK_DURATION.as_secs_f32();
///     }
/// }
/// ```
#[derive(Debug)]
pub struct Actions {
    input: Input,
}

impl Actions {
    /// The actions of `input`.
    pub(crate) fn new(input: Input) -> Self {
        Self { input }
    }

    /// The state of the actions in the current frame, for the systems of the frame schedule.
    /// Its presses and releases are those since the previous frame.
    #[must_use]
    pub fn frame(&self) -> &ActionState {
        self.input.frame()
    }

    /// The state of the actions in the current tick, for the systems of the tick schedule. Its
    /// presses and releases are those since the previous tick.
    #[must_use]
    pub fn tick(&self) -> &ActionState {
        self.input.tick()
    }

    /// The actions and their bindings.
    #[must_use]
    pub fn input(&self) -> &Input {
        &self.input
    }

    /// The actions and their bindings, to change the bindings while the game runs.
    ///
    /// The game loop updates the input and samples its ticks itself: the game never calls
    /// [`Input::update`] nor [`Input::sample_tick`].
    #[must_use]
    pub fn input_mut(&mut self) -> &mut Input {
        &mut self.input
    }

    /// Starts a new frame, with the events of the platform.
    pub(crate) fn update(&mut self, events: &[Event]) {
        self.input.update(events);
    }

    /// Samples the state of the actions for the next tick.
    pub(crate) fn sample_tick(&mut self) {
        self.input.sample_tick();
    }
}

impl Resource for Actions {}

/// The time of the current frame, for the systems of the frame schedule.
///
/// The systems of the tick schedule do not need it: each tick advances the simulation by
/// [`TICK_DURATION`](fresnel_ecs::TICK_DURATION).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Time {
    delta: Duration,
    alpha: f32,
}

impl Time {
    /// The time elapsed since the previous frame, to animate the presentation.
    #[must_use]
    pub fn delta(&self) -> Duration {
        self.delta
    }

    /// How far the frame is between the last tick and the next one: from `0.0`, on the last
    /// tick, to below `1.0`, just before the next one. The frame draws the simulation that far
    /// between the previous tick and the last one (see [`Position`](crate::Position)).
    #[must_use]
    pub fn alpha(&self) -> f32 {
        self.alpha
    }

    /// The time of a new frame.
    pub(crate) fn new(delta: Duration, alpha: f32) -> Self {
        Self { delta, alpha }
    }
}

impl Resource for Time {}

/// Whether the game asked to exit.
///
/// A system that calls [`Exit::request`] stops the game loop at the end of its tick or of its
/// frame. Closing the window stops it too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Exit {
    requested: bool,
}

impl Exit {
    /// Asks the game loop to stop.
    pub fn request(&mut self) {
        self.requested = true;
    }

    /// Whether the game asked to exit.
    #[must_use]
    pub fn is_requested(&self) -> bool {
        self.requested
    }
}

impl Resource for Exit {}
