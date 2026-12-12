//! The inspector: the components of the entity selected. Until it edits them, it says how many entities are
//! selected.

use egui::Ui;

use crate::selection::Selection;

/// Shows the inspector of `selection` in `ui`.
pub(super) fn show(ui: &mut Ui, selection: &Selection) {
    ui.heading("Inspector");
    match selection.numbers().count() {
        0 => ui.weak("Nothing selected"),
        1 => ui.weak("1 entity selected"),
        count => ui.weak(format!("{count} entities selected")),
    };
}
