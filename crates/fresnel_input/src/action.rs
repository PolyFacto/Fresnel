//! The game's actions, named by constants.

/// A button action of the game (`jump`, `attack`, `interact`): pressed, held, released, whatever the buttons
/// bound to it.
///
/// The name chooses the action: bindings refer to it, binding files and scripts will name it. By convention
/// `area.what`, e.g. `"player.jump"`.
///
/// ```
/// use fresnel_input::ButtonAction;
///
/// const JUMP: ButtonAction = ButtonAction::new("player.jump");
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ButtonAction {
    name: &'static str,
}

impl ButtonAction {
    /// The button action named `name`.
    #[must_use]
    pub const fn new(name: &'static str) -> Self {
        Self { name }
    }

    /// The action's name.
    #[must_use]
    pub fn name(self) -> &'static str {
        self.name
    }
}

/// An axis action of the game (`move`, `aim`): a 2D direction, whatever the buttons bound to it.
///
/// Named like [`ButtonAction`], e.g. `"player.move"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AxisAction {
    name: &'static str,
}

impl AxisAction {
    /// The axis action named `name`.
    #[must_use]
    pub const fn new(name: &'static str) -> Self {
        Self { name }
    }

    /// The action's name.
    #[must_use]
    pub fn name(self) -> &'static str {
        self.name
    }
}
