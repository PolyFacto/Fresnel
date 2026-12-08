//! Gamepads: their buttons and sticks, named by the engine, whatever the backend that reports them.

/// A button of a gamepad, named by its place: the same binding works on every gamepad.
///
/// The four face buttons are named by where they stand, like the compass: [`South`](Self::South) is A on an
/// Xbox controller and ✕ on a PlayStation one, [`East`](Self::East) is B and ○.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GamepadButton {
    /// The bottom face button: A on Xbox, ✕ on PlayStation.
    South,
    /// The right face button: B on Xbox, ○ on PlayStation.
    East,
    /// The left face button: X on Xbox, □ on PlayStation.
    West,
    /// The top face button: Y on Xbox, △ on PlayStation.
    North,
    /// The upper left shoulder button: LB on Xbox, L1 on PlayStation.
    LeftBumper,
    /// The upper right shoulder button: RB on Xbox, R1 on PlayStation.
    RightBumper,
    /// The lower left shoulder button, pressed most of the way: LT on Xbox, L2 on PlayStation.
    LeftTrigger,
    /// The lower right shoulder button, pressed most of the way: RT on Xbox, R2 on PlayStation.
    RightTrigger,
    /// The left menu button: View on Xbox, Create on PlayStation.
    Select,
    /// The right menu button: Menu on Xbox, Options on PlayStation.
    Start,
    /// The left stick, pushed in: LS on Xbox, L3 on PlayStation.
    LeftStickPress,
    /// The right stick, pushed in: RS on Xbox, R3 on PlayStation.
    RightStickPress,
    /// Up on the directional pad.
    DPadUp,
    /// Down on the directional pad.
    DPadDown,
    /// Left on the directional pad.
    DPadLeft,
    /// Right on the directional pad.
    DPadRight,
}

/// A stick of a gamepad: a 2D direction, x going right and y up, of length 1 at most.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GamepadStick {
    /// The left stick.
    Left,
    /// The right stick.
    Right,
}

impl GamepadStick {
    /// How many sticks a gamepad has.
    pub(crate) const COUNT: usize = 2;

    /// The stick's index, below [`COUNT`](Self::COUNT).
    pub(crate) fn index(self) -> usize {
        match self {
            Self::Left => 0,
            Self::Right => 1,
        }
    }
}

/// The family of a gamepad, which tells the game which button glyphs to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GamepadKind {
    /// An Xbox controller, or one that copies it: A, B, X, Y.
    Xbox,
    /// A PlayStation controller: ✕, ○, □, △.
    PlayStation,
    /// Any other gamepad, whose glyphs the engine does not know.
    Other,
}

/// The device the player used last: the game shows the glyphs of its buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum InputDevice {
    /// The keyboard and the mouse: the device of a PC game until the player touches a gamepad.
    #[default]
    KeyboardMouse,
    /// A gamepad of this family.
    Gamepad(GamepadKind),
}
