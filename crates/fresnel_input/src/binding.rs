//! Bindings: which buttons make which actions. Data, which the game can change while it runs.

use fresnel_core::math::Vec2;
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use crate::action::{AxisAction, ButtonAction};

/// A button of the player's devices: a key, by its place on the keyboard, or a mouse button.
///
/// Keys are physical: [`KeyCode::KeyW`] is the key where W stands on a US keyboard, which is Z on a French one.
/// Bindings made for one layout then work on every layout, with the keys under the same fingers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ButtonInput {
    /// A key of the keyboard.
    Key(KeyCode),
    /// A button of the mouse.
    Mouse(MouseButton),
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

/// Which buttons make which actions: the game's defaults, then the player's choices.
///
/// An action may have several bindings (Space and the left mouse button for `jump`); a button may make several
/// actions. Change them while the game runs with [`Actions::set_bindings`](crate::Actions::set_bindings).
///
/// ```
/// use fresnel_input::{Bindings, ButtonAction, ButtonInput, KeyCode, MouseButton};
///
/// const JUMP: ButtonAction = ButtonAction::new("player.jump");
///
/// let mut bindings = Bindings::new();
/// bindings.bind_button(JUMP, ButtonInput::Key(KeyCode::Space));
/// bindings.bind_button(JUMP, ButtonInput::Mouse(MouseButton::Left));
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bindings {
    buttons: Vec<(ButtonAction, ButtonInput)>,
    axes: Vec<(AxisAction, ButtonAxis)>,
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

    /// Makes `buttons` give the direction of `action`, besides those already bound to it; when several are
    /// held, their directions add up, and the sum is kept within a length of 1.
    pub fn bind_axis(&mut self, action: AxisAction, buttons: ButtonAxis) {
        self.axes.push((action, buttons));
    }

    /// The button bindings, in the order bound.
    pub(crate) fn buttons(&self) -> &[(ButtonAction, ButtonInput)] {
        &self.buttons
    }

    /// The buttons bound to the axis `action`, in the order bound.
    pub(crate) fn axis_buttons(&self, action: AxisAction) -> impl Iterator<Item = &ButtonAxis> {
        self.axes
            .iter()
            .filter(move |(bound, _)| *bound == action)
            .map(|(_, buttons)| buttons)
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
