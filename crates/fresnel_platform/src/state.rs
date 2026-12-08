//! What the presentation knows of the window.

use fresnel_core::math::Vec2;
use fresnel_ecs::Resource;

use crate::settings::WindowMode;

/// The window as the presentation sees it, a resource: its size, its scale factor, its mode, whether it is
/// visible, and where the cursor is.
///
/// The runner inserts it when the window opens and replaces it when the window changes (resize, move to a
/// monitor of another scale, fullscreen toggle, minimize, cursor moved). Presentation systems read it with
/// `Res<WindowState>`; simulation systems never do (`docs/process/coding-conventions.md`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowState {
    width: u32,
    height: u32,
    scale_factor: f64,
    mode: WindowMode,
    is_occluded: bool,
    cursor_position: Option<Vec2>,
}

impl Resource for WindowState {}

impl WindowState {
    pub(crate) fn new(width: u32, height: u32, scale_factor: f64, mode: WindowMode) -> Self {
        Self {
            width,
            height,
            scale_factor,
            mode,
            is_occluded: false,
            cursor_position: None,
        }
    }

    /// Width of the window's drawable area, in physical pixels: what the renderer draws.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height of the window's drawable area, in physical pixels.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Physical pixels per logical pixel, set by the OS for the monitor the window is on: 1.0 at 100 %, 1.5 at
    /// 150 %. User interface sizes are multiplied by it, so that text stays readable on dense screens.
    #[must_use]
    pub fn scale_factor(&self) -> f64 {
        self.scale_factor
    }

    /// How the window covers the screen.
    #[must_use]
    pub fn mode(&self) -> WindowMode {
        self.mode
    }

    /// Whether anything of the window can be seen: `false` while it is minimized or fully hidden. Frames keep
    /// running so that the simulation keeps pace with real time, but there is nothing to draw.
    #[must_use]
    pub fn is_visible(&self) -> bool {
        !self.is_occluded && self.width > 0 && self.height > 0
    }

    /// Where the cursor is over the window's drawable area, in physical pixels from its top-left corner, y
    /// going down: what [`CameraView`](fresnel_render::CameraView) converts to the world. `None` while the
    /// cursor is outside the window, or has not moved over it since it opened.
    #[must_use]
    pub fn cursor_position(&self) -> Option<Vec2> {
        self.cursor_position
    }

    pub(crate) fn set_size(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
    }

    pub(crate) fn set_scale_factor(&mut self, scale_factor: f64) {
        self.scale_factor = scale_factor;
    }

    pub(crate) fn set_mode(&mut self, mode: WindowMode) {
        self.mode = mode;
    }

    pub(crate) fn set_occluded(&mut self, is_occluded: bool) {
        self.is_occluded = is_occluded;
    }

    pub(crate) fn set_cursor_position(&mut self, cursor_position: Option<Vec2>) {
        self.cursor_position = cursor_position;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A visible windowed state of 1280×720 physical pixels.
    fn state() -> WindowState {
        WindowState::new(1280, 720, 1.0, WindowMode::Windowed)
    }

    #[test]
    fn opened_window_is_visible() {
        assert!(state().is_visible());
    }

    #[test]
    fn minimized_window_is_not_visible_until_restored() {
        // Windows reports a minimized window as resized to nothing.
        let mut state = state();
        state.set_size(0, 0);
        assert!(!state.is_visible());
        state.set_size(1280, 720);
        assert!(state.is_visible());
    }

    #[test]
    fn window_of_no_height_is_not_visible() {
        let mut state = state();
        state.set_size(1280, 0);
        assert!(!state.is_visible());
    }

    #[test]
    fn cursor_is_unknown_until_it_moves_over_the_window() {
        let mut state = state();
        assert_eq!(state.cursor_position(), None);
        state.set_cursor_position(Some(Vec2::new(12.5, 40.0)));
        assert_eq!(state.cursor_position(), Some(Vec2::new(12.5, 40.0)));
        state.set_cursor_position(None);
        assert_eq!(state.cursor_position(), None);
    }

    #[test]
    fn occluded_window_is_not_visible_until_shown() {
        let mut state = state();
        state.set_occluded(true);
        assert!(!state.is_visible());
        state.set_occluded(false);
        assert!(state.is_visible());
    }
}
