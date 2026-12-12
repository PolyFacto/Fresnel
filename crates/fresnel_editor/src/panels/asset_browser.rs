//! The asset browser: the game's content as one tree, every layer merged; a scene opens with a double click.

use egui::{CollapsingHeader, ScrollArea, Ui};
use fresnel_assets::{EntryKind, VirtualFileSystem, VirtualPath};
use fresnel_ecs::World;

use super::Action;
use crate::document::is_scene;

/// Shows the asset browser in `ui`, the content of `world`.
pub(super) fn show(ui: &mut Ui, world: &World, actions: &mut Vec<Action>) {
    ui.heading("Assets");
    let Some(files) = world.resource::<VirtualFileSystem>() else {
        ui.weak("No content");
        return;
    };
    ScrollArea::vertical().show(ui, |ui| {
        show_directory(ui, files, &VirtualPath::ROOT, actions);
    });
}

/// Shows the entries of `directory`, each subdirectory as a section opened on demand: only what is open is listed.
fn show_directory(
    ui: &mut Ui,
    files: &VirtualFileSystem,
    directory: &VirtualPath,
    actions: &mut Vec<Action>,
) {
    let Ok(entries) = files.list(directory) else {
        return;
    };
    for entry in entries {
        let name = entry.path.file_name();
        match entry.kind {
            EntryKind::Directory => {
                CollapsingHeader::new(name)
                    .id_salt(entry.path.as_str())
                    .show(ui, |ui| show_directory(ui, files, entry.path, actions));
            }
            EntryKind::File => {
                let response = ui.selectable_label(false, name);
                if is_scene(entry.path) && response.double_clicked() {
                    actions.push(Action::OpenScene(entry.path.clone()));
                }
                response.on_hover_text(entry.path.as_str());
            }
        }
    }
}
