//! The state of a button action: held or not, and its presses and releases as each phase sees them.

use fresnel_app::Phase;

use crate::action::ButtonAction;

/// Presses and releases of an action since it was bound: running totals, wrapping around.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct EdgeCounts {
    presses: u32,
    releases: u32,
}

/// What one phase sees of an action's presses and releases: those between the start of its previous run and the
/// start of its current one.
#[derive(Clone, Copy, Debug, Default)]
struct PhaseEdges {
    /// The totals when the current run of the phase began.
    seen: EdgeCounts,
    was_pressed: bool,
    was_released: bool,
}

impl PhaseEdges {
    /// Starts a run of the phase, which sees the presses and releases up to `counts`.
    fn begin(&mut self, counts: EdgeCounts) {
        self.was_pressed = counts.presses != self.seen.presses;
        self.was_released = counts.releases != self.seen.releases;
        self.seen = counts;
    }
}

/// A button action: how many of its buttons are held, and its presses and releases as the input schedule and the
/// presentation each see them.
///
/// An action is pressed when its first button goes down, and released when its last one goes up: pressing a
/// second button while the first is held changes nothing.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ButtonState {
    action: ButtonAction,
    /// Bound buttons held, counted once per binding.
    held_bindings: u32,
    counts: EdgeCounts,
    input: PhaseEdges,
    presentation: PhaseEdges,
}

impl ButtonState {
    /// The state of `action`, with no button held, no press or release seen.
    pub(crate) fn new(action: ButtonAction) -> Self {
        Self {
            action,
            held_bindings: 0,
            counts: EdgeCounts::default(),
            input: PhaseEdges::default(),
            presentation: PhaseEdges::default(),
        }
    }

    pub(crate) fn action(&self) -> ButtonAction {
        self.action
    }

    /// A button bound to the action went down.
    pub(crate) fn press(&mut self) {
        if self.held_bindings == 0 {
            self.counts.presses = self.counts.presses.wrapping_add(1);
        }
        self.hold();
    }

    /// A button bound to the action is held, without counting as a press: it was down when it was bound.
    pub(crate) fn hold(&mut self) {
        self.held_bindings += 1;
    }

    /// A button bound to the action, held, went up.
    pub(crate) fn release(&mut self) {
        self.held_bindings -= 1;
        if self.held_bindings == 0 {
            self.counts.releases = self.counts.releases.wrapping_add(1);
        }
    }

    /// Starts a run of `phase`: it sees the presses and releases since its previous run began.
    pub(crate) fn begin(&mut self, phase: Phase) {
        let counts = self.counts;
        self.edges_mut(phase).begin(counts);
    }

    pub(crate) fn is_pressed(&self) -> bool {
        self.held_bindings > 0
    }

    /// Whether `phase` sees a press.
    pub(crate) fn was_pressed(&self, phase: Phase) -> bool {
        self.edges(phase).was_pressed
    }

    /// Whether `phase` sees a release.
    pub(crate) fn was_released(&self, phase: Phase) -> bool {
        self.edges(phase).was_released
    }

    fn edges(&self, phase: Phase) -> &PhaseEdges {
        match phase {
            Phase::Input => &self.input,
            Phase::Presentation => &self.presentation,
        }
    }

    fn edges_mut(&mut self, phase: Phase) -> &mut PhaseEdges {
        match phase {
            Phase::Input => &mut self.input,
            Phase::Presentation => &mut self.presentation,
        }
    }
}
