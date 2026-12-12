//! The inspector: the components of the entity selected. Until entities can be selected, it says so.

use egui::Ui;

/// Shows the inspector in `ui`.
pub(super) fn show(ui: &mut Ui) {
    ui.heading("Inspector");
    ui.weak("Nothing selected");
}
