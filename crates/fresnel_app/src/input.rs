//! Input commands: what players ask for, stamped with the tick that consumes it (ADR 0012).

use std::collections::VecDeque;

use fresnel_ecs::{Resource, World};

/// The commands of type `C` sent to the simulation, a resource; systems read those of the running tick with
/// `Res<InputCommands<C>>`.
///
/// Gameplay never reads a key or a button: player input becomes commands (`Move { direction }`,
/// `UseAbility { slot }`, defined by the game), sent with [`App::send_input`](crate::App::send_input). Each
/// command is stamped with the tick that will consume it, and is seen by that tick only, so the simulation
/// stays independent of when the input was read. The same commands, received from the network or a replay
/// file, will drive the simulation the same way.
///
/// A provisional form: it holds the commands of one local player; player identity and the conversion from
/// input actions come with input handling (M2) and networking.
pub struct InputCommands<C> {
    /// Commands not yet consumed, with the tick that consumes them, in the order sent (ticks never decrease).
    queue: VecDeque<(u64, C)>,
    /// How many commands at the front of `queue` belong to the running tick.
    current_len: usize,
}

impl<C: Send + Sync + 'static> Resource for InputCommands<C> {}

impl<C> InputCommands<C> {
    pub(crate) fn new() -> Self {
        Self {
            queue: VecDeque::new(),
            current_len: 0,
        }
    }

    /// The commands of the running tick, in the order they were sent.
    pub fn current(&self) -> impl ExactSizeIterator<Item = &C> {
        self.queue
            .range(..self.current_len)
            .map(|(_, command)| command)
    }

    /// Queues `command` for `tick`, which is never before the tick of a command already queued.
    pub(crate) fn push(&mut self, tick: u64, command: C) {
        debug_assert!(
            self.queue.back().is_none_or(|&(last, _)| last <= tick),
            "input commands are queued in tick order"
        );
        self.queue.push_back((tick, command));
    }

    /// Makes `tick` the running tick: drops the commands of earlier ticks, and exposes those of `tick`.
    fn begin_tick(&mut self, tick: u64) {
        while self.queue.front().is_some_and(|&(stamp, _)| stamp < tick) {
            self.queue.pop_front();
        }
        self.current_len = self
            .queue
            .iter()
            .take_while(|&&(stamp, _)| stamp == tick)
            .count();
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
    fn a_tick_sees_only_its_own_commands_in_the_order_sent() {
        let mut commands = InputCommands::new();
        commands.push(1, "jump");
        commands.push(1, "attack");
        commands.push(3, "dodge");
        commands.begin_tick(0);
        assert!(current(&commands).is_empty());
        commands.begin_tick(1);
        assert_eq!(current(&commands), ["jump", "attack"]);
        commands.begin_tick(2);
        assert!(current(&commands).is_empty());
        commands.begin_tick(3);
        assert_eq!(current(&commands), ["dodge"]);
    }

    #[test]
    fn consumed_commands_are_dropped() {
        let mut commands = InputCommands::new();
        commands.push(0, "jump");
        commands.begin_tick(0);
        commands.begin_tick(1);
        assert!(commands.queue.is_empty());
    }
}
