//! Bindings: which buttons make which actions. Data, which the game can change while it runs.

use fresnel_core::math::Vec2;
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use crate::action::{AxisAction, ButtonAction};
use crate::gamepad::{GamepadButton, GamepadStick};

/// A button of the player's devices: a key, by its place on the keyboard, a mouse button, or a gamepad button.
///
/// Keys are physical: [`KeyCode::KeyW`] is the key where W stands on a US keyboard, which is Z on a French one.
/// Bindings made for one layout then work on every layout, with the keys under the same fingers. Gamepad buttons
/// are named by their place too: [`GamepadButton::South`] is A on Xbox and ✕ on PlayStation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ButtonInput {
    /// A key of the keyboard.
    Key(KeyCode),
    /// A button of the mouse.
    Mouse(MouseButton),
    /// A button of a gamepad: of any gamepad, the player having one.
    Gamepad(GamepadButton),
}

/// Four buttons making a 2D direction, such as W, A, S, D: x goes right, y goes up.
///
/// Holding `right` gives (1, 0); holding `up` and `right` gives the diagonal, of length 1 like the others: the
/// player does not move faster diagonally. Opposite buttons held together cancel out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonAxis {
    /// Gives +y.
    pub up: ButtonInput,
    /// Gives -y.
    pub down: ButtonInput,
    /// Gives -x.
    pub left: ButtonInput,
    /// Gives +x.
    pub right: ButtonInput,
}

impl ButtonAxis {
    /// The direction the buttons give, `is_held` telling which are held; not normalized.
    pub(crate) fn direction(&self, is_held: impl Fn(ButtonInput) -> bool) -> Vec2 {
        let value = |positive: ButtonInput, negative: ButtonInput| {
            f32::from(u8::from(is_held(positive))) - f32::from(u8::from(is_held(negative)))
        };
        Vec2::new(value(self.right, self.left), value(self.up, self.down))
    }
}

/// What gives the direction of an axis action: four buttons, or a gamepad stick.
///
/// [`Bindings::bind_axis`] takes either, as a [`ButtonAxis`] or a [`GamepadStick`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxisInput {
    /// Four buttons, each giving a full direction.
    Buttons(ButtonAxis),
    /// A stick, whose direction is as far as it is pushed.
    Stick(GamepadStick),
}

impl From<ButtonAxis> for AxisInput {
    fn from(buttons: ButtonAxis) -> Self {
        Self::Buttons(buttons)
    }
}

impl From<GamepadStick> for AxisInput {
    fn from(stick: GamepadStick) -> Self {
        Self::Stick(stick)
    }
}

/// Which buttons make which actions: the game's defaults, then the player's choices.
///
/// An action may have several bindings (Space, the left mouse button and the gamepad's A / ✕ for `jump`); a
/// button may make several actions. Change them while the game runs with
/// [`Actions::set_bindings`](crate::Actions::set_bindings).
///
/// ```
/// use fresnel_input::{
///     AxisAction, Bindings, ButtonAction, ButtonInput, GamepadButton, GamepadStick, KeyCode, MouseButton,
/// };
///
/// const JUMP: ButtonAction = ButtonAction::new("player.jump");
/// const MOVE: AxisAction = AxisAction::new("player.move");
///
/// let mut bindings = Bindings::new();
/// bindings.bind_button(JUMP, ButtonInput::Key(KeyCode::Space));
/// bindings.bind_button(JUMP, ButtonInput::Mouse(MouseButton::Left));
/// bindings.bind_button(JUMP, ButtonInput::Gamepad(GamepadButton::South));
/// bindings.bind_axis(MOVE, GamepadStick::Left);
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bindings {
    buttons: Vec<(ButtonAction, ButtonInput)>,
    axes: Vec<(AxisAction, AxisInput)>,
}

impl Bindings {
    /// No binding.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Makes `input` press `action`, besides the buttons already bound to it.
    pub fn bind_button(&mut self, action: ButtonAction, input: ButtonInput) {
        self.buttons.push((action, input));
    }

    /// Makes `input`, a [`ButtonAxis`] or a [`GamepadStick`], give the direction of `action`, besides those
    /// already bound to it; when several give a direction, the directions add up, and the sum is kept within a
    /// length of 1.
    pub fn bind_axis(&mut self, action: AxisAction, input: impl Into<AxisInput>) {
        self.axes.push((action, input.into()));
    }

    /// The button bindings, in the order bound.
    pub(crate) fn buttons(&self) -> &[(ButtonAction, ButtonInput)] {
        &self.buttons
    }

    /// Every axis action bound, once each, in the order first bound.
    pub(crate) fn axis_actions(&self) -> impl Iterator<Item = AxisAction> + '_ {
        self.axes
            .iter()
            .enumerate()
            .filter(|&(index, (action, _))| {
                !self.axes[..index]
                    .iter()
                    .any(|(earlier, _)| earlier == action)
            })
            .map(|(_, &(action, _))| action)
    }

    /// The inputs bound to the axis `action`, in the order bound.
    pub(crate) fn axis_inputs(&self, action: AxisAction) -> impl Iterator<Item = &AxisInput> {
        self.axes
            .iter()
            .filter(move |(bound, _)| *bound == action)
            .map(|(_, input)| input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP: ButtonInput = ButtonInput::Key(KeyCode::KeyW);
    const RIGHT: ButtonInput = ButtonInput::Key(KeyCode::KeyD);
    const AXIS: ButtonAxis = ButtonAxis {
        up: UP,
        down: ButtonInput::Key(KeyCode::KeyS),
        left: ButtonInput::Key(KeyCode::KeyA),
        right: RIGHT,
    };

    #[test]
    fn axis_direction_follows_the_held_buttons() {
        assert_eq!(AXIS.direction(|_| false), Vec2::ZERO);
        assert_eq!(AXIS.direction(|input| input == UP), Vec2::Y);
        assert_eq!(
            AXIS.direction(|input| input == UP || input == RIGHT),
            Vec2::ONE
        );
    }

    #[test]
    fn opposite_axis_buttons_cancel_out() {
        assert_eq!(AXIS.direction(|_| true), Vec2::ZERO);
    }
}
