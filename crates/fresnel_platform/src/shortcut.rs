//! Keyboard shortcuts the platform answers itself, before the game's input handling.

use winit::event::ElementState;
use winit::keyboard::{KeyCode, PhysicalKey};

/// The key showing and hiding the profiling overlay, in profiled builds.
#[cfg(feature = "profiling")]
const PROFILING_OVERLAY_KEY: KeyCode = KeyCode::F3;
/// The key showing the next debug view of the frame (a layer of the G-buffer), in development builds.
#[cfg(feature = "dev")]
const DEBUG_VIEW_KEY: KeyCode = KeyCode::F4;

/// Whether a key event is the fullscreen shortcut, Alt+Enter: the PC convention, on either Enter key. Held keys
/// repeat their events; only the first press counts, so that holding the keys does not toggle over and over.
pub(crate) fn is_fullscreen_toggle(
    key: PhysicalKey,
    state: ElementState,
    is_repeat: bool,
    is_alt_held: bool,
) -> bool {
    let is_enter = matches!(
        key,
        PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter)
    );
    is_enter && state == ElementState::Pressed && !is_repeat && is_alt_held
}

/// Whether a key event is the profiling overlay's shortcut, F3: its first press, not its repeats.
#[cfg(feature = "profiling")]
pub(crate) fn is_profiling_overlay_toggle(
    key: PhysicalKey,
    state: ElementState,
    is_repeat: bool,
) -> bool {
    is_first_press_of(PROFILING_OVERLAY_KEY, key, state, is_repeat)
}

/// Whether a key event is the debug view's shortcut, F4: its first press, not its repeats.
#[cfg(feature = "dev")]
pub(crate) fn is_debug_view_switch(key: PhysicalKey, state: ElementState, is_repeat: bool) -> bool {
    is_first_press_of(DEBUG_VIEW_KEY, key, state, is_repeat)
}

/// Whether a key event is the first press of `shortcut`: held keys repeat their events, which must not act over
/// and over.
#[cfg(any(feature = "profiling", feature = "dev"))]
fn is_first_press_of(
    shortcut: KeyCode,
    key: PhysicalKey,
    state: ElementState,
    is_repeat: bool,
) -> bool {
    key == PhysicalKey::Code(shortcut) && state == ElementState::Pressed && !is_repeat
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTER: PhysicalKey = PhysicalKey::Code(KeyCode::Enter);

    #[test]
    fn alt_enter_toggles_on_either_enter_key() {
        assert!(is_fullscreen_toggle(
            ENTER,
            ElementState::Pressed,
            false,
            true
        ));
        assert!(is_fullscreen_toggle(
            PhysicalKey::Code(KeyCode::NumpadEnter),
            ElementState::Pressed,
            false,
            true
        ));
    }

    #[test]
    fn enter_without_alt_does_not_toggle() {
        assert!(!is_fullscreen_toggle(
            ENTER,
            ElementState::Pressed,
            false,
            false
        ));
    }

    #[test]
    fn release_and_repeat_do_not_toggle() {
        assert!(!is_fullscreen_toggle(
            ENTER,
            ElementState::Released,
            false,
            true
        ));
        assert!(!is_fullscreen_toggle(
            ENTER,
            ElementState::Pressed,
            true,
            true
        ));
    }

    #[test]
    fn other_keys_with_alt_do_not_toggle() {
        assert!(!is_fullscreen_toggle(
            PhysicalKey::Code(KeyCode::Space),
            ElementState::Pressed,
            false,
            true
        ));
    }

    #[cfg(feature = "profiling")]
    #[test]
    fn f3_toggles_the_profiling_overlay_once_per_press() {
        let f3 = PhysicalKey::Code(KeyCode::F3);
        assert!(is_profiling_overlay_toggle(
            f3,
            ElementState::Pressed,
            false
        ));
        assert!(!is_profiling_overlay_toggle(
            f3,
            ElementState::Pressed,
            true
        ));
        assert!(!is_profiling_overlay_toggle(
            f3,
            ElementState::Released,
            false
        ));
        assert!(!is_profiling_overlay_toggle(
            PhysicalKey::Code(KeyCode::F4),
            ElementState::Pressed,
            false
        ));
    }

    #[cfg(feature = "dev")]
    #[test]
    fn f4_switches_the_debug_view_once_per_press() {
        let f4 = PhysicalKey::Code(KeyCode::F4);
        assert!(is_debug_view_switch(f4, ElementState::Pressed, false));
        assert!(!is_debug_view_switch(f4, ElementState::Pressed, true));
        assert!(!is_debug_view_switch(f4, ElementState::Released, false));
        assert!(!is_debug_view_switch(
            PhysicalKey::Code(KeyCode::F3),
            ElementState::Pressed,
            false
        ));
    }
}
