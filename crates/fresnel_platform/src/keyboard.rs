//! The keys of the keyboard.

/// A key of the keyboard, named after its position on a US QWERTY keyboard.
///
/// A key is a physical position, not the character it types: [`Key::W`] is the key above
/// [`Key::S`] on every layout, `Z` on a French AZERTY keyboard. Bindings of actions use these
/// positions, so that the default controls fall under the same fingers on every layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// The `A` key of a US QWERTY layout.
    A,
    /// The `B` key of a US QWERTY layout.
    B,
    /// The `C` key of a US QWERTY layout.
    C,
    /// The `D` key of a US QWERTY layout.
    D,
    /// The `E` key of a US QWERTY layout.
    E,
    /// The `F` key of a US QWERTY layout.
    F,
    /// The `G` key of a US QWERTY layout.
    G,
    /// The `H` key of a US QWERTY layout.
    H,
    /// The `I` key of a US QWERTY layout.
    I,
    /// The `J` key of a US QWERTY layout.
    J,
    /// The `K` key of a US QWERTY layout.
    K,
    /// The `L` key of a US QWERTY layout.
    L,
    /// The `M` key of a US QWERTY layout.
    M,
    /// The `N` key of a US QWERTY layout.
    N,
    /// The `O` key of a US QWERTY layout.
    O,
    /// The `P` key of a US QWERTY layout.
    P,
    /// The `Q` key of a US QWERTY layout.
    Q,
    /// The `R` key of a US QWERTY layout.
    R,
    /// The `S` key of a US QWERTY layout.
    S,
    /// The `T` key of a US QWERTY layout.
    T,
    /// The `U` key of a US QWERTY layout.
    U,
    /// The `V` key of a US QWERTY layout.
    V,
    /// The `W` key of a US QWERTY layout.
    W,
    /// The `X` key of a US QWERTY layout.
    X,
    /// The `Y` key of a US QWERTY layout.
    Y,
    /// The `Z` key of a US QWERTY layout.
    Z,
    /// The `0` key of the main block, above the letters.
    Digit0,
    /// The `1` key of the main block, above the letters.
    Digit1,
    /// The `2` key of the main block, above the letters.
    Digit2,
    /// The `3` key of the main block, above the letters.
    Digit3,
    /// The `4` key of the main block, above the letters.
    Digit4,
    /// The `5` key of the main block, above the letters.
    Digit5,
    /// The `6` key of the main block, above the letters.
    Digit6,
    /// The `7` key of the main block, above the letters.
    Digit7,
    /// The `8` key of the main block, above the letters.
    Digit8,
    /// The `9` key of the main block, above the letters.
    Digit9,
    /// The `F1` function key.
    F1,
    /// The `F2` function key.
    F2,
    /// The `F3` function key.
    F3,
    /// The `F4` function key.
    F4,
    /// The `F5` function key.
    F5,
    /// The `F6` function key.
    F6,
    /// The `F7` function key.
    F7,
    /// The `F8` function key.
    F8,
    /// The `F9` function key.
    F9,
    /// The `F10` function key.
    F10,
    /// The `F11` function key.
    F11,
    /// The `F12` function key.
    F12,
    /// The `F13` function key.
    F13,
    /// The `F14` function key.
    F14,
    /// The `F15` function key.
    F15,
    /// The `F16` function key.
    F16,
    /// The `F17` function key.
    F17,
    /// The `F18` function key.
    F18,
    /// The `F19` function key.
    F19,
    /// The `F20` function key.
    F20,
    /// The `F21` function key.
    F21,
    /// The `F22` function key.
    F22,
    /// The `F23` function key.
    F23,
    /// The `F24` function key.
    F24,
    /// The `Escape` key.
    Escape,
    /// The `Enter` key of the main block.
    Enter,
    /// The `Backspace` key.
    Backspace,
    /// The `Tab` key.
    Tab,
    /// The space bar.
    Space,
    /// The `-` key of a US layout.
    Minus,
    /// The `=` key of a US layout.
    Equals,
    /// The `[` key of a US layout.
    LeftBracket,
    /// The `]` key of a US layout.
    RightBracket,
    /// The `\` key of a US layout.
    Backslash,
    /// The key next to `Enter` on ISO keyboards, `#` on a UK layout.
    NonUsHash,
    /// The `;` key of a US layout.
    Semicolon,
    /// The `'` key of a US layout.
    Apostrophe,
    /// The `` ` `` key of a US layout, left of `1`.
    Grave,
    /// The `,` key of a US layout.
    Comma,
    /// The `.` key of a US layout.
    Period,
    /// The `/` key of a US layout.
    Slash,
    /// The key next to left `Shift` on ISO keyboards, `<` on a French layout.
    NonUsBackslash,
    /// The `Caps Lock` key.
    CapsLock,
    /// The `Print Screen` key.
    PrintScreen,
    /// The `Scroll Lock` key.
    ScrollLock,
    /// The `Pause` key.
    Pause,
    /// The `Insert` key.
    Insert,
    /// The `Home` key.
    Home,
    /// The `Page Up` key.
    PageUp,
    /// The `Delete` key.
    Delete,
    /// The `End` key.
    End,
    /// The `Page Down` key.
    PageDown,
    /// The right arrow.
    Right,
    /// The left arrow.
    Left,
    /// The down arrow.
    Down,
    /// The up arrow.
    Up,
    /// The `Num Lock` key.
    NumLock,
    /// The `0` key of the numeric keypad.
    Numpad0,
    /// The `1` key of the numeric keypad.
    Numpad1,
    /// The `2` key of the numeric keypad.
    Numpad2,
    /// The `3` key of the numeric keypad.
    Numpad3,
    /// The `4` key of the numeric keypad.
    Numpad4,
    /// The `5` key of the numeric keypad.
    Numpad5,
    /// The `6` key of the numeric keypad.
    Numpad6,
    /// The `7` key of the numeric keypad.
    Numpad7,
    /// The `8` key of the numeric keypad.
    Numpad8,
    /// The `9` key of the numeric keypad.
    Numpad9,
    /// The `/` key of the numeric keypad.
    NumpadDivide,
    /// The `*` key of the numeric keypad.
    NumpadMultiply,
    /// The `-` key of the numeric keypad.
    NumpadMinus,
    /// The `+` key of the numeric keypad.
    NumpadPlus,
    /// The `Enter` key of the numeric keypad.
    NumpadEnter,
    /// The `.` key of the numeric keypad.
    NumpadPeriod,
    /// The `=` key of the numeric keypad.
    NumpadEquals,
    /// The context menu key, between the right `Windows` key and right `Ctrl`.
    ContextMenu,
    /// The left `Ctrl` key.
    LeftCtrl,
    /// The left `Shift` key.
    LeftShift,
    /// The left `Alt` key.
    LeftAlt,
    /// The left `Windows` key, or the left `Super` key on Linux.
    LeftSuper,
    /// The right `Ctrl` key.
    RightCtrl,
    /// The right `Shift` key.
    RightShift,
    /// The right `Alt` key, `AltGr` on many layouts.
    RightAlt,
    /// The right `Windows` key, or the right `Super` key on Linux.
    RightSuper,
}

impl Key {
    /// The key at the position of an SDL scancode, or `None` for a key the engine does not know,
    /// such as the media keys.
    #[expect(
        clippy::too_many_lines,
        reason = "one arm per key: the table reads best in one piece"
    )]
    pub(crate) fn from_scancode(scancode: sdl3::keyboard::Scancode) -> Option<Self> {
        use sdl3::keyboard::Scancode as Sdl;
        let key = match scancode {
            Sdl::A => Self::A,
            Sdl::B => Self::B,
            Sdl::C => Self::C,
            Sdl::D => Self::D,
            Sdl::E => Self::E,
            Sdl::F => Self::F,
            Sdl::G => Self::G,
            Sdl::H => Self::H,
            Sdl::I => Self::I,
            Sdl::J => Self::J,
            Sdl::K => Self::K,
            Sdl::L => Self::L,
            Sdl::M => Self::M,
            Sdl::N => Self::N,
            Sdl::O => Self::O,
            Sdl::P => Self::P,
            Sdl::Q => Self::Q,
            Sdl::R => Self::R,
            Sdl::S => Self::S,
            Sdl::T => Self::T,
            Sdl::U => Self::U,
            Sdl::V => Self::V,
            Sdl::W => Self::W,
            Sdl::X => Self::X,
            Sdl::Y => Self::Y,
            Sdl::Z => Self::Z,
            Sdl::_0 => Self::Digit0,
            Sdl::_1 => Self::Digit1,
            Sdl::_2 => Self::Digit2,
            Sdl::_3 => Self::Digit3,
            Sdl::_4 => Self::Digit4,
            Sdl::_5 => Self::Digit5,
            Sdl::_6 => Self::Digit6,
            Sdl::_7 => Self::Digit7,
            Sdl::_8 => Self::Digit8,
            Sdl::_9 => Self::Digit9,
            Sdl::F1 => Self::F1,
            Sdl::F2 => Self::F2,
            Sdl::F3 => Self::F3,
            Sdl::F4 => Self::F4,
            Sdl::F5 => Self::F5,
            Sdl::F6 => Self::F6,
            Sdl::F7 => Self::F7,
            Sdl::F8 => Self::F8,
            Sdl::F9 => Self::F9,
            Sdl::F10 => Self::F10,
            Sdl::F11 => Self::F11,
            Sdl::F12 => Self::F12,
            Sdl::F13 => Self::F13,
            Sdl::F14 => Self::F14,
            Sdl::F15 => Self::F15,
            Sdl::F16 => Self::F16,
            Sdl::F17 => Self::F17,
            Sdl::F18 => Self::F18,
            Sdl::F19 => Self::F19,
            Sdl::F20 => Self::F20,
            Sdl::F21 => Self::F21,
            Sdl::F22 => Self::F22,
            Sdl::F23 => Self::F23,
            Sdl::F24 => Self::F24,
            Sdl::Escape => Self::Escape,
            Sdl::Return => Self::Enter,
            Sdl::Backspace => Self::Backspace,
            Sdl::Tab => Self::Tab,
            Sdl::Space => Self::Space,
            Sdl::Minus => Self::Minus,
            Sdl::Equals => Self::Equals,
            Sdl::LeftBracket => Self::LeftBracket,
            Sdl::RightBracket => Self::RightBracket,
            Sdl::Backslash => Self::Backslash,
            Sdl::NonUsHash => Self::NonUsHash,
            Sdl::Semicolon => Self::Semicolon,
            Sdl::Apostrophe => Self::Apostrophe,
            Sdl::Grave => Self::Grave,
            Sdl::Comma => Self::Comma,
            Sdl::Period => Self::Period,
            Sdl::Slash => Self::Slash,
            Sdl::NonUsBackslash => Self::NonUsBackslash,
            Sdl::CapsLock => Self::CapsLock,
            Sdl::PrintScreen => Self::PrintScreen,
            Sdl::ScrollLock => Self::ScrollLock,
            Sdl::Pause => Self::Pause,
            Sdl::Insert => Self::Insert,
            Sdl::Home => Self::Home,
            Sdl::PageUp => Self::PageUp,
            Sdl::Delete => Self::Delete,
            Sdl::End => Self::End,
            Sdl::PageDown => Self::PageDown,
            Sdl::Right => Self::Right,
            Sdl::Left => Self::Left,
            Sdl::Down => Self::Down,
            Sdl::Up => Self::Up,
            Sdl::NumLockClear => Self::NumLock,
            Sdl::Kp0 => Self::Numpad0,
            Sdl::Kp1 => Self::Numpad1,
            Sdl::Kp2 => Self::Numpad2,
            Sdl::Kp3 => Self::Numpad3,
            Sdl::Kp4 => Self::Numpad4,
            Sdl::Kp5 => Self::Numpad5,
            Sdl::Kp6 => Self::Numpad6,
            Sdl::Kp7 => Self::Numpad7,
            Sdl::Kp8 => Self::Numpad8,
            Sdl::Kp9 => Self::Numpad9,
            Sdl::KpDivide => Self::NumpadDivide,
            Sdl::KpMultiply => Self::NumpadMultiply,
            Sdl::KpMinus => Self::NumpadMinus,
            Sdl::KpPlus => Self::NumpadPlus,
            Sdl::KpEnter => Self::NumpadEnter,
            Sdl::KpPeriod => Self::NumpadPeriod,
            Sdl::KpEquals => Self::NumpadEquals,
            Sdl::Application => Self::ContextMenu,
            Sdl::LCtrl => Self::LeftCtrl,
            Sdl::LShift => Self::LeftShift,
            Sdl::LAlt => Self::LeftAlt,
            Sdl::LGui => Self::LeftSuper,
            Sdl::RCtrl => Self::RightCtrl,
            Sdl::RShift => Self::RightShift,
            Sdl::RAlt => Self::RightAlt,
            Sdl::RGui => Self::RightSuper,
            _ => return None,
        };
        Some(key)
    }
}
