//! The state of the player's actions at one moment, by name: how scripts read input.

use fresnel_core::math::Vec2;
use fresnel_ecs::Resource;

/// The state of every action of the player at one moment, by the action's name, a value scripts read
/// (`input.just_pressed("hole.restart")`).
///
/// The input crate fills one before each tick, sent to the simulation as a command
/// ([`InputCommands<ActionSnapshot>`](crate::InputCommands)): the simulation's scripts read input through
/// commands, as all gameplay does (ADR 0012), so a replay sends them again. It fills another, a resource, before
/// each frame's presentation, for the presentation's scripts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActionSnapshot {
    buttons: Vec<ButtonSnapshot>,
    axes: Vec<(&'static str, Vec2)>,
}

impl Resource for ActionSnapshot {}

/// The state of a button action at one moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonSnapshot {
    /// The action's name.
    pub name: &'static str,
    /// Whether one of its buttons at least is held.
    pub is_pressed: bool,
    /// Whether it was pressed since the previous tick, or frame.
    pub just_pressed: bool,
    /// Whether it was released since the previous tick, or frame.
    pub just_released: bool,
}

impl ActionSnapshot {
    /// Forgets every action, keeping the memory for the next snapshot.
    pub fn clear(&mut self) {
        self.buttons.clear();
        self.axes.clear();
    }

    /// Records the state of a button action.
    pub fn push_button(&mut self, button: ButtonSnapshot) {
        self.buttons.push(button);
    }

    /// Records the direction of the axis action `name`, x right and y up, of length 1 at most.
    pub fn push_axis(&mut self, name: &'static str, direction: Vec2) {
        self.axes.push((name, direction));
    }

    /// The state of the button action `name`, if the snapshot has it.
    #[must_use]
    pub fn button(&self, name: &str) -> Option<&ButtonSnapshot> {
        self.buttons.iter().find(|button| button.name == name)
    }

    /// The direction of the axis action `name`, if the snapshot has it.
    #[must_use]
    pub fn axis(&self, name: &str) -> Option<Vec2> {
        self.axes
            .iter()
            .find_map(|&(axis, direction)| (axis == name).then_some(direction))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_are_found_by_name_until_cleared() {
        let mut snapshot = ActionSnapshot::default();
        let jump = ButtonSnapshot {
            name: "test.jump",
            is_pressed: true,
            just_pressed: true,
            just_released: false,
        };
        snapshot.push_button(jump);
        snapshot.push_axis("test.move", Vec2::Y);
        assert_eq!(snapshot.button("test.jump"), Some(&jump));
        assert_eq!(snapshot.button("test.fire"), None);
        assert_eq!(snapshot.axis("test.move"), Some(Vec2::Y));
        snapshot.clear();
        assert_eq!(snapshot, ActionSnapshot::default());
    }
}
