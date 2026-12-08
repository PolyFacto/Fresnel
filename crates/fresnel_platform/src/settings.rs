//! How the window opens, and how it covers the screen.

use winit::window::Fullscreen;

use crate::pacing::FramePacing;

/// How the window covers the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WindowMode {
    /// A resizable window with the system's borders and title bar.
    #[default]
    Windowed,
    /// A borderless window covering the whole monitor it is on. The display mode never changes: switching to
    /// another window is instant, and the game renders at the monitor's resolution.
    BorderlessFullscreen,
}

impl WindowMode {
    /// The other mode: what the fullscreen shortcut (Alt+Enter) switches to.
    #[must_use]
    pub fn toggled(self) -> Self {
        match self {
            Self::Windowed => Self::BorderlessFullscreen,
            Self::BorderlessFullscreen => Self::Windowed,
        }
    }

    /// The mode as `winit` sets it on a window.
    pub(crate) fn fullscreen(self) -> Option<Fullscreen> {
        match self {
            Self::Windowed => None,
            // `None`: the monitor the window is on.
            Self::BorderlessFullscreen => Some(Fullscreen::Borderless(None)),
        }
    }
}

/// How the window opens, and how often its frames run at first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowSettings {
    /// Text of the title bar and of the task bar entry: the game's name.
    pub title: String,
    /// Width of the window in [`WindowMode::Windowed`], in logical pixels: the OS multiplies it by the display's
    /// scale factor (1.5 on a screen set to 150 %).
    pub width: u32,
    /// Height of the window in [`WindowMode::Windowed`], in logical pixels.
    pub height: u32,
    /// How the window covers the screen when it opens.
    pub mode: WindowMode,
    /// VSync and frame rate limit at startup; the [`FramePacing`] resource changes them while the game runs.
    pub pacing: FramePacing,
}

impl WindowSettings {
    /// Default width of the window, in logical pixels: 720p, which fits every screen of the hardware targets.
    pub const DEFAULT_WIDTH: u32 = 1280;
    /// Default height of the window, in logical pixels.
    pub const DEFAULT_HEIGHT: u32 = 720;

    /// A window titled `title`, of the default size, opening in [`WindowMode::Windowed`], with the default
    /// [`FramePacing`] (VSync on, no limit).
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            width: Self::DEFAULT_WIDTH,
            height: Self::DEFAULT_HEIGHT,
            mode: WindowMode::Windowed,
            pacing: FramePacing::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggling_twice_gives_back_the_mode() {
        for mode in [WindowMode::Windowed, WindowMode::BorderlessFullscreen] {
            assert_ne!(mode.toggled(), mode);
            assert_eq!(mode.toggled().toggled(), mode);
        }
    }

    #[test]
    fn only_fullscreen_mode_is_fullscreen() {
        assert_eq!(WindowMode::Windowed.fullscreen(), None);
        assert_eq!(
            WindowMode::BorderlessFullscreen.fullscreen(),
            Some(Fullscreen::Borderless(None))
        );
    }
}
