//! Keyboard shortcuts the platform answers itself, before the game's input handling.

use winit::event::ElementState;
use winit::keyboard::{KeyCode, PhysicalKey};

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
}
