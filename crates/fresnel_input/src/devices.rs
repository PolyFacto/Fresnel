//! The state of the devices, kept up to date from the events of the platform, and the value of
//! each binding in that state.

use fresnel_math::Vec2;
use fresnel_platform::{Event, GamepadAxis, GamepadButton, GamepadId, Key, MouseButton};

use crate::{Axis2dBinding, AxisBinding, AxisDirection, ButtonBinding};

/// Below this distance from its centre, a stick or a trigger reads as `0.0`: a stick at rest
/// never sits exactly at its centre. Beyond it, the value is rescaled to still reach `1.0`.
const DEAD_ZONE: f32 = 0.15;

/// How far a gamepad axis must be pushed to press a [`ButtonBinding::GamepadAxis`].
const AXIS_PRESS_THRESHOLD: f32 = 0.5;

/// Below how far a gamepad axis must come back to release a [`ButtonBinding::GamepadAxis`].
/// Lower than [`AXIS_PRESS_THRESHOLD`], so that an axis resting near the threshold does not
/// press and release the button at each small movement.
const AXIS_RELEASE_THRESHOLD: f32 = 0.4;

/// How many axes a gamepad has (see [`axis_index`]).
const AXIS_COUNT: usize = 6;

/// The keys, mouse buttons and gamepads currently held down or pushed.
///
/// Only a few inputs are held at once, so they are kept in short lists rather than in tables of
/// every key.
#[derive(Debug, Default)]
pub(crate) struct Devices {
    keys: Vec<Key>,
    mouse_buttons: Vec<MouseButton>,
    gamepads: Vec<Gamepad>,
}

/// The state of one gamepad.
#[derive(Debug)]
struct Gamepad {
    id: GamepadId,
    buttons: Vec<GamepadButton>,
    /// The value of each axis, indexed by [`axis_index`].
    axes: [f32; AXIS_COUNT],
}

impl Devices {
    /// Updates the state with an event. Returns whether a button binding may have changed.
    pub(crate) fn apply(&mut self, event: &Event) -> bool {
        match *event {
            Event::KeyPressed { key, repeat } => !repeat && insert(&mut self.keys, key),
            Event::KeyReleased { key } => remove(&mut self.keys, &key),
            Event::MouseButtonPressed { button, .. } => insert(&mut self.mouse_buttons, button),
            Event::MouseButtonReleased { button, .. } => remove(&mut self.mouse_buttons, &button),
            Event::GamepadAdded { gamepad, .. } => {
                self.gamepad(gamepad);
                false
            }
            Event::GamepadRemoved { gamepad } => {
                let before = self.gamepads.len();
                self.gamepads.retain(|known| known.id != gamepad);
                self.gamepads.len() != before
            }
            Event::GamepadButtonPressed { gamepad, button } => {
                insert(&mut self.gamepad(gamepad).buttons, button)
            }
            Event::GamepadButtonReleased { gamepad, button } => {
                remove(&mut self.gamepad(gamepad).buttons, &button)
            }
            Event::GamepadAxisMoved {
                gamepad,
                axis,
                value,
            } => {
                self.gamepad(gamepad).axes[axis_index(axis)] = value;
                true
            }
            _ => false,
        }
    }

    /// The state of a gamepad, added if it is not known yet.
    fn gamepad(&mut self, id: GamepadId) -> &mut Gamepad {
        if let Some(index) = self.gamepads.iter().position(|known| known.id == id) {
            return &mut self.gamepads[index];
        }
        self.gamepads.push(Gamepad {
            id,
            buttons: Vec::new(),
            axes: [0.0; AXIS_COUNT],
        });
        let last = self.gamepads.len() - 1;
        &mut self.gamepads[last]
    }

    /// Whether a button binding is held. `was_held` says whether its action was held before, to
    /// release a gamepad axis below a lower threshold than the one that pressed it.
    pub(crate) fn is_held(&self, binding: ButtonBinding, was_held: bool) -> bool {
        match binding {
            ButtonBinding::Key(key) => self.keys.contains(&key),
            ButtonBinding::Mouse(button) => self.mouse_buttons.contains(&button),
            ButtonBinding::Gamepad(button) => self
                .gamepads
                .iter()
                .any(|gamepad| gamepad.buttons.contains(&button)),
            ButtonBinding::GamepadAxis(axis, direction) => {
                let sign = match direction {
                    AxisDirection::Negative => -1.0,
                    AxisDirection::Positive => 1.0,
                };
                let threshold = if was_held {
                    AXIS_RELEASE_THRESHOLD
                } else {
                    AXIS_PRESS_THRESHOLD
                };
                self.gamepads
                    .iter()
                    .any(|gamepad| gamepad.axes[axis_index(axis)] * sign >= threshold)
            }
        }
    }

    /// The value of an axis binding, from `-1.0` to `1.0`.
    pub(crate) fn axis(&self, binding: AxisBinding) -> f32 {
        match binding {
            AxisBinding::Gamepad(axis) => {
                let raw = self
                    .gamepads
                    .iter()
                    .map(|gamepad| gamepad.axes[axis_index(axis)])
                    .fold(0.0, strongest);
                apply_dead_zone(raw)
            }
            AxisBinding::Buttons { negative, positive } => {
                self.button_value(positive) - self.button_value(negative)
            }
        }
    }

    /// The vector of a 2D axis binding, no longer than `1.0`.
    pub(crate) fn axis_2d(&self, binding: Axis2dBinding) -> Vec2 {
        match binding {
            Axis2dBinding::Stick(stick) => {
                let (x, y) = stick.axes();
                self.gamepads
                    .iter()
                    .map(|gamepad| {
                        apply_dead_zone_2d(Vec2::new(
                            gamepad.axes[axis_index(x)],
                            gamepad.axes[axis_index(y)],
                        ))
                    })
                    .fold(Vec2::ZERO, longest)
            }
            Axis2dBinding::Buttons {
                up,
                down,
                left,
                right,
            } => Vec2::new(
                self.button_value(right) - self.button_value(left),
                self.button_value(down) - self.button_value(up),
            )
            .clamp_length_max(1.0),
        }
    }

    /// `1.0` while a button binding is held, `0.0` otherwise.
    fn button_value(&self, binding: ButtonBinding) -> f32 {
        if self.is_held(binding, false) {
            1.0
        } else {
            0.0
        }
    }
}

/// Of two axis values, the one pushed further, or `a` when they are pushed as far.
pub(crate) fn strongest(a: f32, b: f32) -> f32 {
    if b.abs() > a.abs() { b } else { a }
}

/// Of two vectors, the longer one, or `a` when they are as long.
pub(crate) fn longest(a: Vec2, b: Vec2) -> Vec2 {
    if b.length_squared() > a.length_squared() {
        b
    } else {
        a
    }
}

/// The position of an axis in [`Gamepad::axes`].
fn axis_index(axis: GamepadAxis) -> usize {
    match axis {
        GamepadAxis::LeftX => 0,
        GamepadAxis::LeftY => 1,
        GamepadAxis::RightX => 2,
        GamepadAxis::RightY => 3,
        GamepadAxis::LeftTrigger => 4,
        GamepadAxis::RightTrigger => 5,
    }
}

/// A value of one axis with the dead zone removed, rescaled to still reach `1.0`.
fn apply_dead_zone(value: f32) -> f32 {
    let distance = value.abs();
    if distance <= DEAD_ZONE {
        0.0
    } else {
        value.signum() * ((distance - DEAD_ZONE) / (1.0 - DEAD_ZONE)).min(1.0)
    }
}

/// The position of a stick with the dead zone removed around its centre, rescaled to still reach
/// a length of `1.0`. The direction is kept, unlike with a dead zone per axis, which would pull
/// it towards the axes.
fn apply_dead_zone_2d(position: Vec2) -> Vec2 {
    let distance = position.length();
    if distance <= DEAD_ZONE {
        Vec2::ZERO
    } else {
        position * (apply_dead_zone(distance) / distance)
    }
}

/// Adds `item` to the list if it is not there. Returns whether it was added.
fn insert<T: PartialEq>(list: &mut Vec<T>, item: T) -> bool {
    if list.contains(&item) {
        false
    } else {
        list.push(item);
        true
    }
}

/// Removes `item` from the list if it is there. Returns whether it was removed.
fn remove<T: PartialEq>(list: &mut Vec<T>, item: &T) -> bool {
    match list.iter().position(|known| known == item) {
        Some(index) => {
            list.swap_remove(index);
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPSILON: f32 = 1e-6;

    #[test]
    fn dead_zone_reads_zero_then_rescales_to_one() {
        assert!(apply_dead_zone(0.1).abs() < EPSILON);
        assert!(apply_dead_zone(-DEAD_ZONE).abs() < EPSILON);
        assert!((apply_dead_zone(1.0) - 1.0).abs() < EPSILON);
        assert!((apply_dead_zone(-1.0) + 1.0).abs() < EPSILON);
        let half = DEAD_ZONE + (1.0 - DEAD_ZONE) / 2.0;
        assert!((apply_dead_zone(half) - 0.5).abs() < EPSILON);
    }

    #[test]
    fn dead_zone_2d_keeps_the_direction() {
        assert_eq!(apply_dead_zone_2d(Vec2::new(0.1, 0.1)), Vec2::ZERO);
        let diagonal = apply_dead_zone_2d(Vec2::new(0.6, 0.6));
        assert!((diagonal.x - diagonal.y).abs() < EPSILON);
        let full = apply_dead_zone_2d(Vec2::new(1.0, 0.0));
        assert!((full.x - 1.0).abs() < EPSILON);
    }

    #[test]
    fn every_axis_has_its_own_index() {
        let axes = [
            GamepadAxis::LeftX,
            GamepadAxis::LeftY,
            GamepadAxis::RightX,
            GamepadAxis::RightY,
            GamepadAxis::LeftTrigger,
            GamepadAxis::RightTrigger,
        ];
        let mut indices: Vec<usize> = axes.into_iter().map(axis_index).collect();
        indices.sort_unstable();
        assert_eq!(indices, (0..AXIS_COUNT).collect::<Vec<_>>());
    }
}
