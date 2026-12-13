//! The content browser's bar: back and forward through the folders visited, Add (a folder, a scene, a prefab of the selected entities, into the folder shown), the
//! folder's path, each of its folders opening it and taking dropped items, the search, the filters by kind, and the
//! tiles' size.

use egui::{Slider, TextEdit, Ui};
use fresnel_assets::VirtualPath;

use super::grid::{TILE_SIDES, set_tile_side, tile_side};
use super::items::ItemKind;
use super::menus::{MenuTarget, add_entries};
use super::visits::Step;
use super::{ContentBrowser, drop_into};
use crate::panels::Action;

/// Width of the search field, in points.
const SEARCH_WIDTH: f32 = 140.0;
/// The root's name in the folder's path.
const ROOT_NAME: &str = "Content";

/// Shows the bar in `ui`.
pub(super) fn show(
    ui: &mut Ui,
    browser: &mut ContentBrowser,
    target: &mut MenuTarget<'_>,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        for step in Step::ALL {
            let button = egui::Button::new(step.glyph());
            let is_possible = browser.visits.can_step(step);
            if ui
                .add_enabled(is_possible, button)
                .on_hover_text(step.hint())
                .clicked()
            {
                browser.step(step);
            }
        }
        ui.menu_button("+ Add", |ui| add_entries(ui, &browser.folder, target));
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
