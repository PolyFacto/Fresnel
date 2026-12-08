//! Gamepads in development builds, through `gilrs` (feature `dev`): their buttons and sticks, reported to the
//! game's actions. Release builds will read gamepads through Steam Input instead (ADR 0028).

use fresnel_core::math::Vec2;
use fresnel_core::{info, profile_scope, warn};
use fresnel_input::{Actions, ButtonInput, GamepadButton, GamepadKind, GamepadStick, InputDevice};
use gilrs::ev::filter::{Filter, axis_dpad_to_button};
use gilrs::{Axis, Button, Event, EventType, Gamepad, GamepadId, Gilrs, GilrsBuilder};

/// How far a stick must be pushed, of its full travel, before it counts: a stick at rest drifts off its center,
/// more as it wears. A fifth is about what Xbox controllers need (XInput's own dead zone is 24 %), and leaves
/// PlayStation ones, which drift less, plenty of travel.
const STICK_DEAD_ZONE: f32 = 0.2;

/// USB vendor id of Microsoft, maker of Xbox controllers.
const MICROSOFT_VENDOR_ID: u16 = 0x045e;
/// USB vendor id of Sony, maker of PlayStation controllers.
const SONY_VENDOR_ID: u16 = 0x054c;

/// The gamepads, read through `gilrs`, polled once per frame.
pub(crate) struct Gamepads {
    gilrs: Gilrs,
    /// Whether the window has the focus: without it, the gamepads' buttons and sticks are ignored, like the
    /// keyboard's.
    is_focused: bool,
}

impl Gamepads {
    /// The gamepads of the system, those already plugged in logged; `None`, with a warning, if the system does
    /// not let `gilrs` read them: the game runs on, without gamepads.
    pub(crate) fn new() -> Option<Self> {
        // gilrs' own filters would apply the dead zone the driver reports, which differs between systems: the
        // dead zone is applied here instead, the same everywhere. Only the directional pad filter is kept, in
        // `poll`.
        let gilrs = match GilrsBuilder::new().with_default_filters(false).build() {
            Ok(gilrs) => gilrs,
            Err(error) => {
                warn!("gamepads unavailable: {error}");
                return None;
            }
        };
        for (_, gamepad) in gilrs.gamepads() {
            log_gamepad("gamepad found", &gamepad);
        }
        Some(Self {
            gilrs,
            is_focused: true,
        })
    }

    /// The window gained or lost the focus.
    pub(crate) fn set_focused(&mut self, is_focused: bool) {
        self.is_focused = is_focused;
    }

    /// Reports the gamepad events since the previous poll to `actions`, if the game has some; logs gamepads
    /// connected and disconnected.
    pub(crate) fn poll(&mut self, mut actions: Option<&mut Actions>) {
        profile_scope!("platform.gamepads");
        // Some systems report the directional pad as two axes: the filter turns them into its four buttons.
        while let Some(event) = self
            .gilrs
            .next_event()
            .filter_ev(&axis_dpad_to_button, &mut self.gilrs)
        {
            self.handle(event, actions.as_deref_mut());
        }
    }

    fn handle(&self, Event { id, event, .. }: Event, actions: Option<&mut Actions>) {
        match event {
            EventType::Connected => log_gamepad("gamepad connected", &self.gilrs.gamepad(id)),
            EventType::Disconnected => {
                log_gamepad("gamepad disconnected", &self.gilrs.gamepad(id));
                if let Some(actions) = actions {
                    actions.release_gamepads();
                }
            }
            _ if !self.is_focused => {}
            EventType::ButtonPressed(button, _) => {
                if let (Some(actions), Some(button)) = (actions, engine_button(button)) {
                    actions.press(ButtonInput::Gamepad(button));
                    actions.set_last_device(self.device(id));
                }
            }
            EventType::ButtonReleased(button, _) => {
                if let (Some(actions), Some(button)) = (actions, engine_button(button)) {
                    actions.release(ButtonInput::Gamepad(button));
                }
            }
            EventType::AxisChanged(axis, ..) => {
                if let (Some(actions), Some(stick)) = (actions, stick_of(axis)) {
                    let direction = self.stick_direction(id, stick);
                    actions.set_stick(stick, direction);
                    if direction != Vec2::ZERO {
                        actions.set_last_device(self.device(id));
                    }
                }
            }
            _ => {}
        }
    }

    /// The direction of `stick` on gamepad `id`, past its dead zone. Both of its axes are read from gilrs'
    /// state, which an event of either updates: the dead zone is a circle, and needs both.
    fn stick_direction(&self, id: GamepadId, stick: GamepadStick) -> Vec2 {
        let (x, y) = match stick {
            GamepadStick::Left => (Axis::LeftStickX, Axis::LeftStickY),
            GamepadStick::Right => (Axis::RightStickX, Axis::RightStickY),
        };
        let gamepad = self.gilrs.gamepad(id);
        outside_dead_zone(Vec2::new(gamepad.value(x), gamepad.value(y)))
    }

    fn device(&self, id: GamepadId) -> InputDevice {
        InputDevice::Gamepad(kind_of_vendor(self.gilrs.gamepad(id).vendor_id()))
    }
}

/// Logs `what` happened to `gamepad`, with its name and family.
fn log_gamepad(what: &str, gamepad: &Gamepad<'_>) {
    let kind = kind_of_vendor(gamepad.vendor_id());
    info!("{what}: {} ({kind:?})", gamepad.name());
}

/// The engine's name of a gilrs button; `None` for the buttons games do not bind: the system's (Xbox, PS),
/// those of rare gamepads (C, Z) and unknown ones.
fn engine_button(button: Button) -> Option<GamepadButton> {
    Some(match button {
        Button::South => GamepadButton::South,
        Button::East => GamepadButton::East,
        Button::West => GamepadButton::West,
        Button::North => GamepadButton::North,
        Button::LeftTrigger => GamepadButton::LeftBumper,
        Button::RightTrigger => GamepadButton::RightBumper,
        Button::LeftTrigger2 => GamepadButton::LeftTrigger,
        Button::RightTrigger2 => GamepadButton::RightTrigger,
        Button::Select => GamepadButton::Select,
        Button::Start => GamepadButton::Start,
        Button::LeftThumb => GamepadButton::LeftStickPress,
        Button::RightThumb => GamepadButton::RightStickPress,
        Button::DPadUp => GamepadButton::DPadUp,
        Button::DPadDown => GamepadButton::DPadDown,
        Button::DPadLeft => GamepadButton::DPadLeft,
        Button::DPadRight => GamepadButton::DPadRight,
        Button::Mode | Button::C | Button::Z | Button::Unknown => return None,
    })
}

/// The stick `axis` belongs to; `None` for the other axes, which the directional pad filter turns into buttons.
fn stick_of(axis: Axis) -> Option<GamepadStick> {
    match axis {
        Axis::LeftStickX | Axis::LeftStickY => Some(GamepadStick::Left),
        Axis::RightStickX | Axis::RightStickY => Some(GamepadStick::Right),
        _ => None,
    }
}

/// The family of a gamepad made by `vendor_id`, which some systems do not report.
fn kind_of_vendor(vendor_id: Option<u16>) -> GamepadKind {
    match vendor_id {
        Some(MICROSOFT_VENDOR_ID) => GamepadKind::Xbox,
        Some(SONY_VENDOR_ID) => GamepadKind::PlayStation,
        _ => GamepadKind::Other,
    }
}

/// The direction of a stick pushed to `raw`: zero within the dead zone, then growing from zero at its edge to a
/// length of 1 at the full travel, so that the player keeps fine control just past it. Sticks whose travel is
/// a square reach past 1 in the diagonals: kept within 1.
fn outside_dead_zone(raw: Vec2) -> Vec2 {
    let length = raw.length();
    if length <= STICK_DEAD_ZONE {
        return Vec2::ZERO;
    }
    let scaled = ((length - STICK_DEAD_ZONE) / (1.0 - STICK_DEAD_ZONE)).min(1.0);
    raw * (scaled / length)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tolerance of float comparisons.
    const EPSILON: f32 = 1e-6;
    /// USB vendor id of Nintendo: a maker whose glyphs the engine does not know yet.
    const NINTENDO_VENDOR_ID: u16 = 0x057e;

    #[test]
    fn a_stick_within_its_dead_zone_is_centered() {
        assert_eq!(outside_dead_zone(Vec2::ZERO), Vec2::ZERO);
        assert_eq!(outside_dead_zone(Vec2::new(0.1, -0.1)), Vec2::ZERO);
        assert_eq!(outside_dead_zone(Vec2::X * STICK_DEAD_ZONE), Vec2::ZERO);
    }

    #[test]
    fn a_stick_grows_from_zero_past_its_dead_zone_to_one_at_full_travel() {
        let just_past = outside_dead_zone(Vec2::X * (STICK_DEAD_ZONE + 0.01));
        assert!(just_past.x > 0.0 && just_past.x < 0.05);
        assert!((outside_dead_zone(Vec2::NEG_Y) - Vec2::NEG_Y).length() < EPSILON);
        let halfway = outside_dead_zone(Vec2::X * (1.0 + STICK_DEAD_ZONE) / 2.0);
        assert!((halfway.x - 0.5).abs() < EPSILON);
    }

    #[test]
    fn a_stick_keeps_its_direction_and_stays_within_one() {
        let corner = outside_dead_zone(Vec2::ONE);
        assert!((corner.length() - 1.0).abs() < EPSILON);
        assert!((corner.x - corner.y).abs() < EPSILON);
    }

    #[test]
    fn gamepads_are_told_apart_by_their_maker() {
        assert_eq!(kind_of_vendor(Some(MICROSOFT_VENDOR_ID)), GamepadKind::Xbox);
        assert_eq!(
            kind_of_vendor(Some(SONY_VENDOR_ID)),
            GamepadKind::PlayStation
        );
        assert_eq!(kind_of_vendor(Some(NINTENDO_VENDOR_ID)), GamepadKind::Other);
        assert_eq!(kind_of_vendor(None), GamepadKind::Other);
    }

    #[test]
    fn gilrs_triggers_are_the_engines_bumpers_and_triggers() {
        assert_eq!(
            engine_button(Button::LeftTrigger),
            Some(GamepadButton::LeftBumper)
        );
        assert_eq!(
            engine_button(Button::RightTrigger2),
            Some(GamepadButton::RightTrigger)
        );
    }

    #[test]
    fn system_and_unknown_buttons_are_not_reported() {
        for button in [Button::Mode, Button::C, Button::Z, Button::Unknown] {
            assert_eq!(engine_button(button), None);
        }
    }

    #[test]
    fn only_stick_axes_move_sticks() {
        assert_eq!(stick_of(Axis::LeftStickY), Some(GamepadStick::Left));
        assert_eq!(stick_of(Axis::RightStickX), Some(GamepadStick::Right));
        assert_eq!(stick_of(Axis::DPadX), None);
        assert_eq!(stick_of(Axis::LeftZ), None);
    }
}
