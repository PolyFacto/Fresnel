//! Bindings: the inputs of the devices that drive each kind of action.

use fresnel_platform::{GamepadAxis, GamepadButton, Key, MouseButton};

/// An input that presses a [`ButtonAction`](crate::ButtonAction): a key, a mouse button, a
/// gamepad button, or a gamepad axis pushed past half of its course. The axis releases the
/// action once back below `0.4`, so that it does not flicker while it rests near `0.5`.
///
/// Keys, mouse buttons and gamepad buttons convert into it, so that
/// [`Input::bind`](crate::Input::bind) takes them directly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ButtonBinding {
    /// A key of the keyboard, named after its position (see [`Key`]).
    Key(Key),
    /// A button of the mouse.
    Mouse(MouseButton),
    /// A button of any gamepad.
    Gamepad(GamepadButton),
    /// An axis of any gamepad, pushed in the given direction past half of its course, and
    /// released below `0.4`: a trigger used as a button, for example.
    GamepadAxis(GamepadAxis, AxisDirection),
}

impl From<Key> for ButtonBinding {
    fn from(key: Key) -> Self {
        Self::Key(key)
    }
}

impl From<MouseButton> for ButtonBinding {
    fn from(button: MouseButton) -> Self {
        Self::Mouse(button)
    }
}

impl From<GamepadButton> for ButtonBinding {
    fn from(button: GamepadButton) -> Self {
        Self::Gamepad(button)
    }
}

/// A direction along an axis of a gamepad.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AxisDirection {
    /// Towards `-1.0`: left or up for a stick.
    Negative,
    /// Towards `1.0`: right or down for a stick, pressed for a trigger.
    Positive,
}

/// An input that drives an [`AxisAction`](crate::AxisAction), from `-1.0` to `1.0`.
///
/// A gamepad axis converts into it, so that [`Input::bind`](crate::Input::bind) takes one
/// directly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AxisBinding {
    /// An axis of any gamepad, with its value as the platform gives it (see [`GamepadAxis`]),
    /// past a dead zone.
    Gamepad(GamepadAxis),
    /// Two buttons: the value is `-1.0` while `negative` is held, `1.0` while `positive` is,
    /// and `0.0` while both or neither are.
    Buttons {
        /// The button that pushes the value towards `-1.0`.
        negative: ButtonBinding,
        /// The button that pushes the value towards `1.0`.
        positive: ButtonBinding,
    },
}

impl From<GamepadAxis> for AxisBinding {
    fn from(axis: GamepadAxis) -> Self {
        Self::Gamepad(axis)
    }
}

/// An input that drives an [`Axis2dAction`](crate::Axis2dAction): a vector no longer than `1.0`,
/// with `x` to the right and `y` down, as on the screen and on the sticks.
///
/// A [`Stick`] converts into it, so that [`Input::bind`](crate::Input::bind) takes one directly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis2dBinding {
    /// A stick of any gamepad, past a dead zone.
    Stick(Stick),
    /// Four buttons, one per direction. Two buttons held together give a diagonal of length
    /// `1.0`, so that moving diagonally is not faster.
    Buttons {
        /// The button that pushes the vector up, towards `-y`.
        up: ButtonBinding,
        /// The button that pushes the vector down, towards `+y`.
        down: ButtonBinding,
        /// The button that pushes the vector left, towards `-x`.
        left: ButtonBinding,
        /// The button that pushes the vector right, towards `+x`.
        right: ButtonBinding,
    },
}

impl Axis2dBinding {
    /// The `W`, `A`, `S` and `D` keys, by their position: `Z`, `Q`, `S` and `D` on a French
    /// AZERTY keyboard.
    pub const WASD: Self = Self::Buttons {
        up: ButtonBinding::Key(Key::W),
        down: ButtonBinding::Key(Key::S),
        left: ButtonBinding::Key(Key::A),
        right: ButtonBinding::Key(Key::D),
    };

    /// The arrow keys.
    pub const ARROWS: Self = Self::Buttons {
        up: ButtonBinding::Key(Key::Up),
        down: ButtonBinding::Key(Key::Down),
        left: ButtonBinding::Key(Key::Left),
        right: ButtonBinding::Key(Key::Right),
    };
}

impl From<Stick> for Axis2dBinding {
    fn from(stick: Stick) -> Self {
        Self::Stick(stick)
    }
}

/// A stick of a gamepad.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stick {
    /// The left stick.
    Left,
    /// The right stick.
    Right,
}

impl Stick {
    /// The horizontal and vertical axes of the stick.
    pub(crate) fn axes(self) -> (GamepadAxis, GamepadAxis) {
        match self {
            Self::Left => (GamepadAxis::LeftX, GamepadAxis::LeftY),
            Self::Right => (GamepadAxis::RightX, GamepadAxis::RightY),
        }
    }
}
