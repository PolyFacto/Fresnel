//! The content browser's tree of folders: a click opens one, items dropped on one go into it. Packed sprites, items
//! rather than folders, are left out. The sections leading to the folder shown open when it was opened elsewhere.

use egui::collapsing_header::CollapsingState;
use egui::text::LayoutJob;
use egui::{ScrollArea, TextFormat, Ui};
use fresnel_assets::{VirtualFileSystem, VirtualPath};

use super::items::{FOLDER_COLOR, ItemKind, folders};
use super::{ContentBrowser, drop_into};
use crate::panels::Action;

/// The root's name in the tree.
const ROOT_NAME: &str = "Content";

/// Shows the tree of the content `files` in `ui`.
pub(super) fn show(
    ui: &mut Ui,
    files: &VirtualFileSystem,
    browser: &mut ContentBrowser,
    actions: &mut Vec<Action>,
) {
    ScrollArea::both().auto_shrink(false).show(ui, |ui| {
        folder(ui, files, &VirtualPath::ROOT, browser, actions);
    });
    browser.is_revealing = false;
}

/// Shows `path`'s row, then its folders' if its section is open.
fn folder(
    ui: &mut Ui,
    files: &VirtualFileSystem,
    path: &VirtualPath,
    browser: &mut ContentBrowser,
    actions: &mut Vec<Action>,
) {
    let children = folders(files, path);
    let id = ui.make_persistent_id(("editor.content.tree", path.as_str()));
    let mut state = CollapsingState::load_with_default_open(ui.ctx(), id, path.is_root());
    if browser.is_revealing && browser.folder.is_within(path) && browser.folder != *path {
        state.set_open(true);
    }
    let name = if path.is_root() {
        ROOT_NAME
    } else {
        path.file_name()
    };
    let mut row = |ui: &mut Ui, browser: &mut ContentBrowser| {
        let response = ui.selectable_label(browser.folder == *path, row_text(ui, name));
        drop_into(ui, &response, path, actions);
        if response.clicked() {
            browser.folder = path.clone();
            browser.selected.clear();
        }
    };
    if children.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(ui.spacing().indent);
            row(ui, browser);
        });
        return;
    }
    state.show_header(ui, |ui| row(ui, browser)).body(|ui| {
        for child in &children {
            folder(ui, files, child, browser, actions);
        }
    });
}

/// The text of a folder's row: its glyph, in the folders' color, then its `name`.
fn row_text(ui: &Ui, name: &str) -> LayoutJob {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let mut job = LayoutJob::default();
    let glyph = format!("{} ", ItemKind::Folder.glyph());
    job.append(&glyph, 0.0, TextFormat::simple(font.clone(), FOLDER_COLOR));
    job.append(
        name,
        0.0,
        TextFormat::simple(font, ui.visuals().text_color()),
    );
    job
}
