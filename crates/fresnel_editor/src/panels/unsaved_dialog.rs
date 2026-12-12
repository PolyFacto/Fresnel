//! The question asked before the open scene's unsaved changes would be lost: closing the editor, opening another
//! scene. Save, don't save, or go back to editing (Escape, or a click beside the question).

use egui::{Id, Modal, Ui};

use super::{Action, AfterSaving, UnsavedAnswer};
use crate::document::Document;

/// Asks over the whole window whether to save the scene of `document` before what `waiting` says.
pub(super) fn show(ui: &Ui, document: &Document, waiting: &AfterSaving, actions: &mut Vec<Action>) {
    let scene = document
        .scene()
        .map_or_else(String::new, |(_, path)| path.as_str().to_owned());
    let then = match waiting {
        AfterSaving::Quit => "closing the editor".to_owned(),
        AfterSaving::Open(path) => format!("opening `{path}`"),
    };
    let modal = Modal::new(Id::unique("editor.unsaved")).show(ui.ctx(), |ui| {
        ui.heading("Unsaved changes");
        ui.label(format!("Save the changes to `{scene}` before {then}?"));
        ui.add_space(ui.spacing().item_spacing.y);
        ui.horizontal(|ui| {
            for (label, answer) in [
                ("Save", UnsavedAnswer::Save),
                ("Don't save", UnsavedAnswer::Discard),
                ("Cancel", UnsavedAnswer::Cancel),
            ] {
                if ui.button(label).clicked() {
                    actions.push(Action::AnswerUnsaved(answer));
                }
            }
        });
    });
    if modal.should_close() {
        actions.push(Action::AnswerUnsaved(UnsavedAnswer::Cancel));
    }
}
