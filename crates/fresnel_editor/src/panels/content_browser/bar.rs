//! The content browser's bar: Add (a folder, a scene, a prefab of the selected entities, into the folder shown), the
//! folder's path, each of its folders opening it and taking dropped items, the search, the filters by kind, and the
//! tiles' size.

use egui::{Slider, TextEdit, Ui};
use fresnel_assets::VirtualPath;

use super::grid::{TILE_SIDES, set_tile_side, tile_side};
use super::items::ItemKind;
use super::{ContentBrowser, drop_into};
use crate::new_files::NewFile;
use crate::panels::name_dialog::NameFor;
use crate::panels::{Action, Naming};

/// Width of the search field, in points.
const SEARCH_WIDTH: f32 = 140.0;
/// The root's name in the folder's path.
const ROOT_NAME: &str = "Content";

/// Shows the bar in `ui`; `has_entities_selected` tells whether a prefab can be made of the selected entities.
pub(super) fn show(
    ui: &mut Ui,
    browser: &mut ContentBrowser,
    naming: &mut Option<Naming>,
    has_entities_selected: bool,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        ui.menu_button("+ Add", |ui| {
            let folder = browser.folder.clone();
            if ui.button("New folder…").clicked() {
                *naming = Some(Naming::new(NameFor::NewFolder(folder.clone())));
            }
            if ui.button("New scene…").clicked() {
                *naming = Some(Naming::new(NameFor::NewFile(
                    NewFile::Scene,
                    folder.clone(),
                )));
            }
            let prefab = ui
                .add_enabled(has_entities_selected, egui::Button::new("Make prefab…"))
                .on_disabled_hover_text("Select entities of the scene first");
            if prefab.clicked() {
                *naming = Some(Naming::new(NameFor::NewFile(NewFile::Prefab, folder)));
            }
        });
        ui.separator();
        path_buttons(ui, browser, actions);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut side = tile_side(ui);
            ui.add(Slider::new(&mut side, TILE_SIDES).show_value(false))
                .on_hover_text("Size of the tiles");
            set_tile_side(ui, side);
            for kind in ItemKind::FILTERED.iter().rev() {
                let is_on = browser.kinds.contains(kind);
                if ui.selectable_label(is_on, kind.label()).clicked() {
                    if is_on {
                        browser.kinds.retain(|kept| kept != kind);
                    } else {
                        browser.kinds.push(*kind);
                    }
                }
            }
            ui.add(
                TextEdit::singleline(&mut browser.search)
                    .hint_text("Search")
                    .desired_width(SEARCH_WIDTH),
            );
        });
    });
}

/// Shows the folder's path, from the root: a click on a folder opens it, items dropped on it go into it.
fn path_buttons(ui: &mut Ui, browser: &mut ContentBrowser, actions: &mut Vec<Action>) {
    let mut folders = vec![VirtualPath::ROOT];
    let mut current = browser.folder.clone();
    while !current.is_root() {
        folders.insert(1, current.clone());
        current = current.parent();
    }
    for (index, folder) in folders.into_iter().enumerate() {
        if index > 0 {
            ui.weak("›");
        }
        let name = if folder.is_root() {
            ROOT_NAME
        } else {
            folder.file_name()
        };
        let button = ui.button(name);
        drop_into(ui, &button, &folder, actions);
        if button.clicked() {
            browser.open_folder(folder);
        }
    }
}
