//! The events of the window and the devices, and their translation from the events of SDL.

use sdl3::event::{Event as SdlEvent, WindowEvent};
use sdl3::mouse::MouseWheelDirection;

use crate::gamepad::normalise_axis;
use crate::{GamepadAxis, GamepadButton, GamepadId, GamepadKind, Key, MouseButton, WindowId};

/// Something that happened to the window or to a device since the previous frame.
///
/// Positions and movements of the mouse are in window coordinates (see
/// [`Window::size`](crate::Window::size)).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// The game is asked to quit: by the operating system, or because the last window was closed.
    Quit,
    /// The player asked to close a window, with its close button or a shortcut such as `Alt+F4`.
    /// The window stays open until the game drops it.
    CloseRequested {
        /// The window to close.
        window: WindowId,
    },
    /// The drawable area of a window changed size: the surface drawn into it must be resized.
    Resized {
        /// The window resized.
        window: WindowId,
        /// The new width, in pixels.
        width: u32,
        /// The new height, in pixels.
        height: u32,
    },
    /// A window gained the focus of the keyboard.
    FocusGained {
        /// The window focused.
        window: WindowId,
    },
    /// A window lost the focus of the keyboard. A [`Event::KeyReleased`] follows for every key
    /// still held down.
    FocusLost {
        /// The window that lost the focus.
        window: WindowId,
    },
    /// A key was pressed, or is repeated because it is held down.
    KeyPressed {
        /// The key pressed.
        key: Key,
        /// Whether the press is a repeat of the system, sent while the key is held down.
        repeat: bool,
    },
    /// A key was released.
    KeyReleased {
        /// The key released.
        key: Key,
    },
    /// The mouse moved.
    MouseMoved {
        /// The new horizontal position, from the left of the window.
        x: f32,
        /// The new vertical position, from the top of the window.
        y: f32,
        /// The horizontal movement since the previous position, positive to the right.
        dx: f32,
        /// The vertical movement since the previous position, positive downwards.
        dy: f32,
    },
    /// A button of the mouse was pressed.
    MouseButtonPressed {
        /// The button pressed.
        button: MouseButton,
        /// The horizontal position of the mouse, from the left of the window.
        x: f32,
        /// The vertical position of the mouse, from the top of the window.
        y: f32,
    },
    /// A button of the mouse was released.
    MouseButtonReleased {
        /// The button released.
        button: MouseButton,
        /// The horizontal position of the mouse, from the left of the window.
        x: f32,
        /// The vertical position of the mouse, from the top of the window.
        y: f32,
    },
    /// The wheel of the mouse turned.
    MouseWheel {
        /// The horizontal scroll, positive to the right.
        dx: f32,
        /// The vertical scroll, positive away from the player.
        dy: f32,
    },
    /// A gamepad was plugged in, or was already plugged in when the platform started.
    GamepadAdded {
        /// The gamepad, as the following events about it name it.
        gamepad: GamepadId,
        /// Its family.
        kind: GamepadKind,
    },
    /// A gamepad was unplugged.
    GamepadRemoved {
        /// The gamepad.
        gamepad: GamepadId,
    },
    /// A button of a gamepad was pressed.
    GamepadButtonPressed {
        /// The gamepad.
        gamepad: GamepadId,
        /// The button pressed.
        button: GamepadButton,
    },
    /// A button of a gamepad was released.
    GamepadButtonReleased {
        /// The gamepad.
        gamepad: GamepadId,
        /// The button released.
        button: GamepadButton,
    },
    /// An axis of a gamepad moved: a stick or a trigger.
    GamepadAxisMoved {
        /// The gamepad.
        gamepad: GamepadId,
        /// The axis moved.
        axis: GamepadAxis,
        /// The new value: `-1.0` to `1.0` for a stick, `0.0` to `1.0` for a trigger.
        value: f32,
    },
}

impl Event {
    /// The event matching an event of SDL, or `None` when the engine does not use it.
    ///
    /// [`SdlEvent::GamepadAdded`] is translated by the [`Platform`](crate::Platform), which
    /// opens the gamepad to learn its kind.
    pub(crate) fn from_sdl(event: &SdlEvent) -> Option<Self> {
        let event = match *event {
            SdlEvent::Quit { .. } => Self::Quit,
            SdlEvent::Window {
                window_id,
                win_event,
                ..
            } => return Self::from_window_event(WindowId::from_sdl(window_id), win_event),
            SdlEvent::KeyDown {
                scancode, repeat, ..
            } => Self::KeyPressed {
                key: Key::from_scancode(scancode?)?,
                repeat,
            },
            SdlEvent::KeyUp { scancode, .. } => Self::KeyReleased {
                key: Key::from_scancode(scancode?)?,
            },
            SdlEvent::MouseMotion {
                x, y, xrel, yrel, ..
            } => Self::MouseMoved {
                x,
                y,
                dx: xrel,
                dy: yrel,
            },
            SdlEvent::MouseButtonDown {
                mouse_btn, x, y, ..
            } => Self::MouseButtonPressed {
                button: MouseButton::from_sdl(mouse_btn)?,
                x,
                y,
            },
            SdlEvent::MouseButtonUp {
                mouse_btn, x, y, ..
            } => Self::MouseButtonReleased {
                button: MouseButton::from_sdl(mouse_btn)?,
                x,
                y,
            },
            SdlEvent::MouseWheel {
                x, y, direction, ..
            } => {
                // With "natural scrolling", SDL flips the values and says so: flip them back, so
                // that the same gesture always gives the same sign.
                let sign = if direction == MouseWheelDirection::Flipped {
                    -1.0
                } else {
                    1.0
                };
                Self::MouseWheel {
                    dx: x * sign,
                    dy: y * sign,
                }
            }
            SdlEvent::GamepadRemoved { which, .. } => Self::GamepadRemoved {
                gamepad: GamepadId::from_sdl(which),
            },
            SdlEvent::GamepadButtonDown { which, button, .. } => Self::GamepadButtonPressed {
                gamepad: GamepadId::from_sdl(which),
                button: GamepadButton::from_sdl(button)?,
            },
            SdlEvent::GamepadButtonUp { which, button, .. } => Self::GamepadButtonReleased {
                gamepad: GamepadId::from_sdl(which),
                button: GamepadButton::from_sdl(button)?,
            },
            SdlEvent::GamepadAxisMotion {
                which, axis, value, ..
            } => Self::GamepadAxisMoved {
                gamepad: GamepadId::from_sdl(which),
                axis: GamepadAxis::from_sdl(axis),
                value: normalise_axis(value),
            },
            _ => return None,
        };
        Some(event)
    }

    /// The event matching an event of SDL about a window, or `None` when the engine does not use
    /// it.
    fn from_window_event(window: WindowId, event: WindowEvent) -> Option<Self> {
        let event = match event {
            WindowEvent::CloseRequested => Self::CloseRequested { window },
            // The size in pixels is the one the surface needs. It changes with the size in window
            // coordinates, and also alone, when the window moves to a screen of another scale.
            WindowEvent::PixelSizeChanged(width, height) => Self::Resized {
                window,
                width: u32::try_from(width).ok()?,
                height: u32::try_from(height).ok()?,
            },
            WindowEvent::FocusGained => Self::FocusGained { window },
            WindowEvent::FocusLost => Self::FocusLost { window },
            _ => return None,
        };
        Some(event)
    }
}

#[cfg(test)]
mod tests {
    use sdl3::gamepad::{Axis, Button};
    use sdl3::keyboard::{Mod, Scancode};
    use sdl3::mouse::{MouseButton as SdlMouseButton, MouseState};

    use super::*;

    const WINDOW: u32 = 3;
    const GAMEPAD: u32 = 7;

    fn key_down(scancode: Option<Scancode>, repeat: bool) -> SdlEvent {
        SdlEvent::KeyDown {
            timestamp: 0,
            window_id: WINDOW,
            keycode: None,
            scancode,
            keymod: Mod::NOMOD,
            repeat,
            which: 0,
            raw: 0,
        }
    }

    fn window_event(win_event: WindowEvent) -> SdlEvent {
        SdlEvent::Window {
            timestamp: 0,
            window_id: WINDOW,
            win_event,
        }
    }

    fn wheel(y: f32, direction: MouseWheelDirection) -> SdlEvent {
        SdlEvent::MouseWheel {
            timestamp: 0,
            window_id: WINDOW,
            which: 0,
            x: 0.0,
            y,
            direction,
            mouse_x: 0.0,
            mouse_y: 0.0,
            integer_x: 0,
            integer_y: 0,
        }
    }

    #[test]
    fn keys_are_physical_positions() {
        assert_eq!(
            Event::from_sdl(&key_down(Some(Scancode::W), false)),
            Some(Event::KeyPressed {
                key: Key::W,
                repeat: false
            })
        );
        assert_eq!(
            Event::from_sdl(&key_down(Some(Scancode::_0), true)),
            Some(Event::KeyPressed {
                key: Key::Digit0,
                repeat: true
            })
        );
        assert_eq!(
            Event::from_sdl(&key_down(Some(Scancode::LGui), false)),
            Some(Event::KeyPressed {
                key: Key::LeftSuper,
                repeat: false
            })
        );
    }

    #[test]
    fn unknown_keys_are_dropped() {
        assert_eq!(Event::from_sdl(&key_down(None, false)), None);
        assert_eq!(
            Event::from_sdl(&key_down(Some(Scancode::MediaPlay), false)),
            None
        );
    }

    #[test]
    fn window_events_name_their_window() {
        let window = WindowId::from_sdl(WINDOW);
        assert_eq!(
            Event::from_sdl(&window_event(WindowEvent::CloseRequested)),
            Some(Event::CloseRequested { window })
        );
        assert_eq!(
            Event::from_sdl(&window_event(WindowEvent::PixelSizeChanged(1280, 800))),
            Some(Event::Resized {
                window,
                width: 1280,
                height: 800
            })
        );
        // The size in window coordinates is followed by the size in pixels: only that one counts.
        assert_eq!(
            Event::from_sdl(&window_event(WindowEvent::Resized(640, 400))),
            None
        );
    }

    #[test]
    fn mouse_buttons_carry_their_position() {
        let event = SdlEvent::MouseButtonDown {
            timestamp: 0,
            window_id: WINDOW,
            which: 0,
            mouse_btn: SdlMouseButton::X1,
            clicks: 1,
            x: 10.0,
            y: 20.0,
        };
        assert_eq!(
            Event::from_sdl(&event),
            Some(Event::MouseButtonPressed {
                button: MouseButton::Back,
                x: 10.0,
                y: 20.0
            })
        );
        let event = SdlEvent::MouseMotion {
            timestamp: 0,
            window_id: WINDOW,
            which: 0,
            mousestate: MouseState::from_sdl_state(0),
            x: 5.0,
            y: 6.0,
            xrel: -1.0,
            yrel: 2.0,
        };
        assert_eq!(
            Event::from_sdl(&event),
            Some(Event::MouseMoved {
                x: 5.0,
                y: 6.0,
                dx: -1.0,
                dy: 2.0
            })
        );
    }

    #[test]
    fn flipped_wheel_gives_the_same_sign() {
        let normal = Event::from_sdl(&wheel(1.0, MouseWheelDirection::Normal));
        let flipped = Event::from_sdl(&wheel(-1.0, MouseWheelDirection::Flipped));
        assert_eq!(normal, Some(Event::MouseWheel { dx: 0.0, dy: 1.0 }));
        assert_eq!(normal, flipped);
    }

    #[test]
    fn gamepad_events_name_their_gamepad() {
        let gamepad = GamepadId::from_sdl(GAMEPAD.into());
        let event = SdlEvent::GamepadButtonDown {
            timestamp: 0,
            which: GAMEPAD.into(),
            button: Button::South,
        };
        assert_eq!(
            Event::from_sdl(&event),
            Some(Event::GamepadButtonPressed {
                gamepad,
                button: GamepadButton::South
            })
        );
        let event = SdlEvent::GamepadAxisMotion {
            timestamp: 0,
            which: GAMEPAD.into(),
            axis: Axis::TriggerRight,
            value: i16::MAX,
        };
        assert_eq!(
            Event::from_sdl(&event),
            Some(Event::GamepadAxisMoved {
                gamepad,
                axis: GamepadAxis::RightTrigger,
                value: 1.0
            })
        );
        let event = SdlEvent::GamepadRemoved {
            timestamp: 0,
            which: GAMEPAD.into(),
        };
        assert_eq!(
            Event::from_sdl(&event),
            Some(Event::GamepadRemoved { gamepad })
        );
    }
}
