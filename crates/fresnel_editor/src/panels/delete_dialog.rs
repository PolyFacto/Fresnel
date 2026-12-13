//! The question asked before entries of the content are deleted, for good: what is deleted, and what still names
//! it (scenes, prefabs, lines of scripts and other files), which deleting leaves naming nothing. Delete, or Cancel
//! (Escape, or a click beside the question).

use egui::{Id, Modal, ScrollArea, Ui};

use super::Action;
use super::content_browser::DeleteQuestion;
use crate::content_ops::ContentOp;

/// Height of the lists of the question at most, in points: longer ones scroll.
const LIST_HEIGHT: f32 = 160.0;

/// Asks over the whole window whether to delete what `deleting` holds, if anything; the answer goes to `actions`,
/// and the question goes.
pub(super) fn show(ui: &Ui, deleting: &mut Option<DeleteQuestion>, actions: &mut Vec<Action>) {
    let Some(question) = deleting else {
        return;
    };
    let mut is_done = false;
    let modal = Modal::new(Id::unique("editor.delete_dialog")).show(ui.ctx(), |ui| {
        ui.heading("Delete");
        ui.label("These entries, and everything inside them, will be deleted from the disk:");
        list(
            ui,
            "editor.delete_dialog.paths",
            question.paths.iter().map(ToString::to_string),
        );
        if question.references.is_empty() {
            ui.weak("Nothing in the content names them.");
        } else {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "Still named here, which will name nothing:",
            );
            list(
                ui,
                "editor.delete_dialog.references",
                question.references.iter().cloned(),
            );
        }
        ui.weak("The editor cannot bring them back: only git can, if they were committed.");
        ui.add_space(ui.spacing().item_spacing.y);
        ui.horizontal(|ui| {
            if ui.button("Delete").clicked() {
                actions.push(Action::Content(ContentOp::Delete(question.paths.clone())));
                is_done = true;
            }
            if ui.button("Cancel").clicked() {
                is_done = true;
            }
        });
    });
    if is_done || modal.should_close() {
        *deleting = None;
    }
}

/// Shows `lines` one under the other, scrolled past [`LIST_HEIGHT`].
fn list(ui: &mut Ui, id: &str, lines: impl Iterator<Item = String>) {
    ScrollArea::vertical()
        .id_salt(id)
        .max_height(LIST_HEIGHT)
        .show(ui, |ui| {
            for line in lines {
                ui.monospace(line);
            }
        });
}
