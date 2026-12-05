//! The gamepads: their identifiers, kinds, buttons and axes.

use sdl3::gamepad::{Axis as SdlAxis, Button as SdlButton, GamepadType};
use sdl3::joystick::JoystickId;

/// Identifies a gamepad while it stays plugged in.
///
/// A gamepad that is unplugged then plugged in again gets a new identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GamepadId(u32);

impl GamepadId {
    /// An identifier made from its raw value, to build events without a device: in tests, for
    /// example. A gamepad plugged in gets its identifier from the platform.
    #[must_use]
    pub const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    /// The identifier of a joystick of SDL.
    pub(crate) fn from_sdl(id: JoystickId) -> Self {
        Self(id.into())
    }
}

/// The family of a gamepad, to show the right button names and icons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GamepadKind {
    /// An Xbox 360, Xbox One or Xbox Series controller.
    Xbox,
    /// A `DualShock` 3, `DualShock` 4 or `DualSense` controller.
    PlayStation,
    /// Any other gamepad: SDL maps its buttons on the layout of an Xbox controller.
    Other,
}

impl GamepadKind {
    /// The family of a type of gamepad of SDL.
    pub(crate) fn from_sdl(kind: GamepadType) -> Self {
        match kind {
            GamepadType::Xbox360 | GamepadType::XboxOne => Self::Xbox,
            GamepadType::PS3 | GamepadType::PS4 | GamepadType::PS5 => Self::PlayStation,
            _ => Self::Other,
        }
    }
}

/// A button of a gamepad.
///
/// The four face buttons are named after their position, so that a binding means the same button
/// on every gamepad: [`GamepadButton::South`] is `A` on an Xbox controller and `Cross` on a
/// `PlayStation` controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GamepadButton {
    /// The bottom face button: `A` on Xbox, `Cross` on `PlayStation`.
    South,
    /// The right face button: `B` on Xbox, `Circle` on `PlayStation`.
    East,
    /// The left face button: `X` on Xbox, `Square` on `PlayStation`.
    West,
    /// The top face button: `Y` on Xbox, `Triangle` on `PlayStation`.
    North,
    /// The left middle button: `View` on Xbox, `Share` or `Create` on `PlayStation`.
    Back,
    /// The central button: the `Xbox` button, or the `PS` button.
    Guide,
    /// The right middle button: `Menu` on Xbox, `Options` on `PlayStation`.
    Start,
    /// The left stick, pressed down.
    LeftStick,
    /// The right stick, pressed down.
    RightStick,
    /// The left shoulder button: `LB` on Xbox, `L1` on `PlayStation`.
    LeftShoulder,
    /// The right shoulder button: `RB` on Xbox, `R1` on `PlayStation`.
    RightShoulder,
    /// Up on the directional pad.
    DPadUp,
    /// Down on the directional pad.
    DPadDown,
    /// Left on the directional pad.
    DPadLeft,
    /// Right on the directional pad.
    DPadRight,
    /// The extra button some gamepads have: `Share` on Xbox Series, the microphone button on
    /// `DualSense`.
    Misc,
    /// The upper right paddle on the back, on gamepads that have them.
    RightPaddle1,
    /// The upper left paddle on the back, on gamepads that have them.
    LeftPaddle1,
    /// The lower right paddle on the back, on gamepads that have them.
    RightPaddle2,
    /// The lower left paddle on the back, on gamepads that have them.
    LeftPaddle2,
    /// The touchpad of a `PlayStation` controller, pressed down.
    Touchpad,
}

impl GamepadButton {
    /// The button matching a button of SDL, or `None` for a button the engine does not know.
    pub(crate) fn from_sdl(button: SdlButton) -> Option<Self> {
        let button = match button {
            SdlButton::South => Self::South,
            SdlButton::East => Self::East,
            SdlButton::West => Self::West,
            SdlButton::North => Self::North,
            SdlButton::Back => Self::Back,
            SdlButton::Guide => Self::Guide,
            SdlButton::Start => Self::Start,
            SdlButton::LeftStick => Self::LeftStick,
            SdlButton::RightStick => Self::RightStick,
            SdlButton::LeftShoulder => Self::LeftShoulder,
            SdlButton::RightShoulder => Self::RightShoulder,
            SdlButton::DPadUp => Self::DPadUp,
            SdlButton::DPadDown => Self::DPadDown,
            SdlButton::DPadLeft => Self::DPadLeft,
            SdlButton::DPadRight => Self::DPadRight,
            SdlButton::Misc1 => Self::Misc,
            SdlButton::RightPaddle1 => Self::RightPaddle1,
            SdlButton::LeftPaddle1 => Self::LeftPaddle1,
            SdlButton::RightPaddle2 => Self::RightPaddle2,
            SdlButton::LeftPaddle2 => Self::LeftPaddle2,
            SdlButton::Touchpad => Self::Touchpad,
            _ => return None,
        };
        Some(button)
    }
}

/// An axis of a gamepad.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GamepadAxis {
    /// The left stick, from left (`-1.0`) to right (`1.0`).
    LeftX,
    /// The left stick, from up (`-1.0`) to down (`1.0`).
    LeftY,
    /// The right stick, from left (`-1.0`) to right (`1.0`).
    RightX,
    /// The right stick, from up (`-1.0`) to down (`1.0`).
    RightY,
    /// The left trigger, from released (`0.0`) to fully pressed (`1.0`): `LT` on Xbox, `L2` on
    /// `PlayStation`.
    LeftTrigger,
    /// The right trigger, from released (`0.0`) to fully pressed (`1.0`): `RT` on Xbox, `R2` on
    /// `PlayStation`.
    RightTrigger,
}

impl GamepadAxis {
    /// The axis matching an axis of SDL.
    pub(crate) fn from_sdl(axis: SdlAxis) -> Self {
        match axis {
            SdlAxis::LeftX => Self::LeftX,
            SdlAxis::LeftY => Self::LeftY,
            SdlAxis::RightX => Self::RightX,
            SdlAxis::RightY => Self::RightY,
            SdlAxis::TriggerLeft => Self::LeftTrigger,
            SdlAxis::TriggerRight => Self::RightTrigger,
        }
    }
}

/// The value of an axis of SDL, from `-32768` to `32767`, scaled to `-1.0` to `1.0`.
///
/// `-32768` has no positive counterpart: it is clamped, so that both ends of a stick give the same
/// magnitude. A trigger never goes below `0`, so it gives `0.0` to `1.0`.
pub(crate) fn normalise_axis(value: i16) -> f32 {
    (f32::from(value) / f32::from(i16::MAX)).max(-1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axis_ends_and_centre_are_exact() {
        assert!((normalise_axis(i16::MAX) - 1.0).abs() < f32::EPSILON);
        assert!((normalise_axis(i16::MIN) + 1.0).abs() < f32::EPSILON);
        assert!((normalise_axis(-i16::MAX) + 1.0).abs() < f32::EPSILON);
        assert!(normalise_axis(0).abs() < f32::EPSILON);
    }

    #[test]
    fn xbox_and_playstation_gamepads_are_recognised() {
        assert_eq!(
            GamepadKind::from_sdl(GamepadType::XboxOne),
            GamepadKind::Xbox
        );
        assert_eq!(
            GamepadKind::from_sdl(GamepadType::Xbox360),
            GamepadKind::Xbox
        );
        assert_eq!(
            GamepadKind::from_sdl(GamepadType::PS4),
            GamepadKind::PlayStation
        );
        assert_eq!(
            GamepadKind::from_sdl(GamepadType::PS5),
            GamepadKind::PlayStation
        );
        assert_eq!(
            GamepadKind::from_sdl(GamepadType::NintendoSwitchPro),
            GamepadKind::Other
        );
    }
}
