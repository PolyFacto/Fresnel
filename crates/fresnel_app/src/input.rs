//! Input commands: what players ask for, each seen by the next tick that runs (ADR 0012).

use std::mem;

use fresnel_ecs::{Resource, World};

/// The commands of type `C` sent to the simulation, a resource; simulation systems read those of the running
/// tick with `Res<InputCommands<C>>`.
///
/// Gameplay never reads a key or a button: player input becomes commands (`Move { direction }`,
/// `UseAbility { slot }`, defined by the game). The systems of the app's input schedule, which turn the
/// player's actions into commands before each tick, [`send`](Self::send) them through
/// `ResMut<InputCommands<C>>`; [`App::send_input`](crate::App::send_input) sends one from outside the
/// schedules. A command is seen by the next tick that runs, and by that tick only, so the simulation stays
/// independent of when the input was read. The same commands, received from the network or a replay file, will
/// drive the simulation the same way.
///
/// A provisional form: it holds the commands of one local player; player identity comes with networking.
pub struct InputCommands<C> {
    /// The commands of the running tick, in the order sent.
    current: Vec<C>,
    /// The commands of the next tick, in the order sent.
    next: Vec<C>,
    /// The tick that sees `current`, once a tick has begun.
    current_tick: Option<u64>,
}

impl<C: Send + Sync + 'static> Resource for InputCommands<C> {}

impl<C> InputCommands<C> {
    pub(crate) fn new() -> Self {
        Self {
            current: Vec::new(),
            next: Vec::new(),
            current_tick: None,
        }
    }

    /// The commands of the running tick, in the order they were sent.
    pub fn current(&self) -> impl ExactSizeIterator<Item = &C> {
        self.current.iter()
    }

    /// Sends `command` to the next tick that runs, after the commands already sent to it.
    ///
    /// Simulation systems never send commands: they come from the player, through the input schedule.
    pub fn send(&mut self, command: C) {
        self.next.push(command);
    }

    /// Makes `tick` the running tick: it sees the commands sent since the previous tick began. A tick that runs
    /// again, after it failed, sees its commands again, and those sent since.
    fn begin_tick(&mut self, tick: u64) {
        if self.current_tick == Some(tick) {
            self.current.append(&mut self.next);
            return;
        }
        self.current.clear();
        mem::swap(&mut self.current, &mut self.next);
        self.current_tick = Some(tick);
    }
}

/// Makes `tick` the running tick of the commands of type `C` in `world`, if the world holds them: called by the
/// simulation before each tick, for each type of command the app was given.
pub(crate) fn begin_tick<C: Send + Sync + 'static>(world: &mut World, tick: u64) {
    if let Some(commands) = world.resource_mut::<InputCommands<C>>() {
        commands.begin_tick(tick);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn current(commands: &InputCommands<&'static str>) -> Vec<&'static str> {
        commands.current().copied().collect()
    }

    #[test]
    fn a_tick_sees_only_the_commands_sent_before_it_in_the_order_sent() {
        let mut commands = InputCommands::new();
        commands.begin_tick(0);
        assert!(current(&commands).is_empty());
        commands.send("jump");
        commands.send("attack");
        commands.begin_tick(1);
        assert_eq!(current(&commands), ["jump", "attack"]);
        commands.begin_tick(2);
        assert!(current(&commands).is_empty());
        commands.send("dodge");
        commands.begin_tick(3);
        assert_eq!(current(&commands), ["dodge"]);
    }

    #[test]
    fn a_tick_run_again_sees_its_commands_and_those_sent_since() {
        let mut commands = InputCommands::new();
        commands.send("jump");
        commands.begin_tick(0);
        commands.send("dodge");
        commands.begin_tick(0);
        assert_eq!(current(&commands), ["jump", "dodge"]);
        commands.begin_tick(1);
        assert!(current(&commands).is_empty());
    }
}
