//! The phases of a frame that engine crates prepare the world for.

use fresnel_ecs::World;

/// A schedule a [frame](crate::App::frame) runs, as told to the hooks of
/// [`App::add_phase_hook`](crate::App::add_phase_hook) before it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The input schedule, before each tick of the frame: turns the player's actions into commands.
    Input,
    /// The presentation, once per frame after its ticks.
    Presentation,
}

/// Prepares the world for a phase about to run: what an engine crate needs before the systems of a phase read
/// its resources.
pub type PhaseHook = fn(&mut World, Phase);
