//! The content browser's right-click menus: an item's (a tile's, a folder's of the tree), and an empty area's. The
//! entries adding to a folder are the bar's Add ones; on a folder, they add into it.

use egui::Ui;
use fresnel_assets::VirtualPath;

use super::items::{Item, ItemKind};
use super::{ContentBrowser, open};
use crate::new_files::NewFile;
use crate::panels::name_dialog::NameFor;
use crate::panels::{Action, Naming};
use crate::selection::SelectedSet;

/// What the menus change besides the browser: the entry being named; and whether the open scene's selected entities
/// can make a prefab.
pub(super) struct MenuTarget<'a> {
    pub(super) naming: &'a mut Option<Naming>,
    pub(super) has_entities_selected: bool,
}

/// The entries adding to `folder`: a folder, a scene, an empty prefab, a prefab of the selected entities, each named
/// first.
pub(super) fn add_entries(ui: &mut Ui, folder: &VirtualPath, target: &mut MenuTarget<'_>) {
    if ui.button("New folder…").clicked() {
        *target.naming = Some(Naming::new(NameFor::NewFolder(folder.clone())));
    }
    if ui.button("New scene…").clicked() {
        *target.naming = Some(Naming::new(NameFor::NewFile(
            NewFile::Scene,
            folder.clone(),
        )));
    }
    if ui.button("New prefab…").clicked() {
        *target.naming = Some(Naming::new(NameFor::NewFile(
            NewFile::EmptyPrefab,
            folder.clone(),
        )));
    }
    let prefab = ui
        .add_enabled(
            target.has_entities_selected,
            egui::Button::new("Make prefab…"),
        )
        .on_disabled_hover_text("Select entities of the scene first");
    if prefab.clicked() {
        *target.naming = Some(Naming::new(NameFor::NewFile(
            NewFile::PrefabOfSelection,
            folder.clone(),
        )));
    }
}

/// The items a menu opened on the item at `path` acts on: the selection, if it holds the item; the item alone
/// otherwise.
pub(super) fn acted_on(
    selected: &SelectedSet<VirtualPath>,
    path: &VirtualPath,
) -> Vec<VirtualPath> {
    if selected.contains(path) {
        selected.iter().cloned().collect()
    } else {
        vec![path.clone()]
    }
}

/// The menu of `item`, acting on `paths` (see [`acted_on`]): open it, show it on disk, rename, duplicate, delete;
/// for a folder, the entries adding into it.
pub(super) fn item_menu(
    ui: &mut Ui,
    item: &Item,
    paths: &[VirtualPath],
    browser: &mut ContentBrowser,
    target: &mut MenuTarget<'_>,
    actions: &mut Vec<Action>,
) {
    let opening = match item.kind {
        ItemKind::Folder | ItemKind::Scene | ItemKind::Prefab => Some("Open"),
        ItemKind::Sprite => None,
        ItemKind::Script | ItemKind::Other => Some("Open in its application"),
    };
    if let Some(label) = opening
        && ui.button(label).clicked()
    {
        open(item, browser, actions);
    }
    if ui.button("Show in the file manager").clicked() {
        actions.push(Action::ShowInSystem(item.path.clone()));
    }
    ui.separator();
    let is_alone = paths.len() == 1;
    let rename = egui::Button::new("Rename…").shortcut_text("F2");
    if ui.add_enabled(is_alone, rename).clicked() {
        *target.naming = Some(Naming::new(NameFor::Rename(item.path.clone())));
    }
    if ui
        .add_enabled(is_alone, egui::Button::new("Duplicate…"))
        .clicked()
    {
        *target.naming = Some(Naming::new(NameFor::Duplicate(item.path.clone())));
    }
    let delete = egui::Button::new("Delete…").shortcut_text("Delete");
    if ui.add(delete).clicked() {
        actions.push(Action::AskDelete(paths.to_vec()));
    }
    if item.kind == ItemKind::Folder {
        ui.separator();
        add_entries(ui, &item.path, target);
    }
}
