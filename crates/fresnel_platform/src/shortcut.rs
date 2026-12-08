//! Keyboard shortcuts the platform answers itself, before the game's input handling.

use winit::event::ElementState;
use winit::keyboard::{KeyCode, PhysicalKey};

/// The key showing and hiding the profiling overlay, in profiled builds.
#[cfg(feature = "profiling")]
const PROFILING_OVERLAY_KEY: KeyCode = KeyCode::F3;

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
    key == PhysicalKey::Code(PROFILING_OVERLAY_KEY) && state == ElementState::Pressed && !is_repeat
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
}
