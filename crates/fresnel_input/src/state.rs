//! The state of the actions, read by the game once per frame or once per tick.

use fresnel_math::Vec2;

use crate::action::sealed::Sealed;
use crate::{Axis2dAction, AxisAction, ButtonAction};

/// The state of a [`ButtonAction`]: whether it is held, and whether it was pressed or released
/// since the previous read.
///
/// An action pressed and released between two reads is both "just pressed" and "just released",
/// and not "pressed": the press is never lost, however short it was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ButtonState(u8);

impl ButtonState {
    const PRESSED: u8 = 1;
    const JUST_PRESSED: u8 = 1 << 1;
    const JUST_RELEASED: u8 = 1 << 2;
    const EDGES: u8 = Self::JUST_PRESSED | Self::JUST_RELEASED;

    /// Whether the action is held down.
    #[must_use]
    pub fn pressed(self) -> bool {
        self.0 & Self::PRESSED != 0
    }

    /// Whether the action was pressed since the previous read.
    #[must_use]
    pub fn just_pressed(self) -> bool {
        self.0 & Self::JUST_PRESSED != 0
    }

    /// Whether the action was released since the previous read.
    #[must_use]
    pub fn just_released(self) -> bool {
        self.0 & Self::JUST_RELEASED != 0
    }

    /// Sets whether the action is held, without recording a press or a release.
    pub(crate) fn set_pressed(&mut self, pressed: bool) {
        if pressed {
            self.0 |= Self::PRESSED;
        } else {
            self.0 &= !Self::PRESSED;
        }
    }

    /// The presses and releases of `self`, with whether the action is held from `held`.
    pub(crate) fn with_held(self, held: Self) -> Self {
        Self((self.0 & Self::EDGES) | (held.0 & Self::PRESSED))
    }

    /// Records that the action became held, or released when `pressed` is `false`.
    pub(crate) fn record(&mut self, pressed: bool) {
        if pressed {
            self.0 |= Self::PRESSED | Self::JUST_PRESSED;
        } else {
            self.0 = (self.0 & !Self::PRESSED) | Self::JUST_RELEASED;
        }
    }
}

/// The state of every action of an [`Input`](crate::Input), indexed by their handles.
///
/// [`Input::frame`](crate::Input::frame) gives the one of the current frame, for the presentation,
/// and [`Input::sample_tick`](crate::Input::sample_tick) the one of each fixed tick, for the
/// simulation. A handle is only meaningful for the input that declared it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActionState {
    pub(crate) buttons: Vec<ButtonState>,
    pub(crate) axes: Vec<f32>,
    pub(crate) axes_2d: Vec<Vec2>,
}

impl ActionState {
    /// The state of a button action.
    ///
    /// # Panics
    ///
    /// Panics if the action was declared by another input that has more actions.
    #[must_use]
    pub fn button(&self, action: ButtonAction) -> ButtonState {
        self.buttons[action.index()]
    }

    /// Whether a button action is held down.
    ///
    /// # Panics
    ///
    /// Panics if the action was declared by another input that has more actions.
    #[must_use]
    pub fn pressed(&self, action: ButtonAction) -> bool {
        self.button(action).pressed()
    }

    /// Whether a button action was pressed since the previous read.
    ///
    /// # Panics
    ///
    /// Panics if the action was declared by another input that has more actions.
    #[must_use]
    pub fn just_pressed(&self, action: ButtonAction) -> bool {
        self.button(action).just_pressed()
    }

    /// Whether a button action was released since the previous read.
    ///
    /// # Panics
    ///
    /// Panics if the action was declared by another input that has more actions.
    #[must_use]
    pub fn just_released(&self, action: ButtonAction) -> bool {
        self.button(action).just_released()
    }

    /// The value of an axis action, from `-1.0` to `1.0`.
    ///
    /// # Panics
    ///
    /// Panics if the action was declared by another input that has more actions.
    #[must_use]
    pub fn axis(&self, action: AxisAction) -> f32 {
        self.axes[action.index()]
    }

    /// The vector of a 2D axis action, no longer than `1.0`, with `x` to the right and `y` down.
    ///
    /// # Panics
    ///
    /// Panics if the action was declared by another input that has more actions.
    #[must_use]
    pub fn axis_2d(&self, action: Axis2dAction) -> Vec2 {
        self.axes_2d[action.index()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_then_a_release_keeps_both_edges() {
        let mut state = ButtonState::default();
        state.record(true);
        state.record(false);
        assert!(!state.pressed());
        assert!(state.just_pressed());
        assert!(state.just_released());
    }

    #[test]
    fn with_held_keeps_the_edges_and_takes_the_held_bit() {
        let mut edges = ButtonState::default();
        edges.record(true);
        edges.record(false);
        let mut held = ButtonState::default();
        held.record(true);
        let state = edges.with_held(held);
        assert!(state.pressed());
        assert!(state.just_pressed());
        assert!(state.just_released());
    }
}
