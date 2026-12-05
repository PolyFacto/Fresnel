//! The buttons of the mouse.

/// A button of the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseButton {
    /// The left button.
    Left,
    /// The middle button, often the wheel pressed down.
    Middle,
    /// The right button.
    Right,
    /// The first side button, usually "back".
    Back,
    /// The second side button, usually "forward".
    Forward,
}

impl MouseButton {
    /// The button matching a button of SDL, or `None` for a button the engine does not know.
    pub(crate) fn from_sdl(button: sdl3::mouse::MouseButton) -> Option<Self> {
        use sdl3::mouse::MouseButton as Sdl;
        match button {
            Sdl::Left => Some(Self::Left),
            Sdl::Middle => Some(Self::Middle),
            Sdl::Right => Some(Self::Right),
            Sdl::X1 => Some(Self::Back),
            Sdl::X2 => Some(Self::Forward),
            Sdl::Unknown => None,
        }
    }
}
