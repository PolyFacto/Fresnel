//! The content browser's tree of folders: a click opens one, items dropped on one go into it, a right click lists
//! what can be done with it alone, whatever the tiles selected. Packed sprites, items rather than folders, are left
//! out. The sections leading to the folder shown open when it was opened elsewhere.

use egui::collapsing_header::CollapsingState;
use egui::text::LayoutJob;
use egui::{ScrollArea, TextFormat, Ui};
use fresnel_assets::{VirtualFileSystem, VirtualPath};

use super::items::{FOLDER_COLOR, Item, ItemKind, folders};
use super::menus::{MenuTarget, add_entries, item_menu};
use super::{ContentBrowser, drop_into};
use crate::panels::Action;

/// The root's name in the tree.
const ROOT_NAME: &str = "Content";

/// Shows the tree of the content `files` in `ui`.
pub(super) fn show(
    ui: &mut Ui,
    files: &VirtualFileSystem,
    browser: &mut ContentBrowser,
    target: &mut MenuTarget<'_>,
    actions: &mut Vec<Action>,
) {
    ScrollArea::both().auto_shrink(false).show(ui, |ui| {
        let mut tree = Tree {
            files,
            browser,
            target,
            actions,
        };
        tree.folder(ui, &VirtualPath::ROOT);
    });
    browser.is_revealing = false;
}

/// The tree being shown: the content, and what its rows change.
struct Tree<'a, 'target> {
    files: &'a VirtualFileSystem,
    browser: &'a mut ContentBrowser,
    target: &'a mut MenuTarget<'target>,
    actions: &'a mut Vec<Action>,
}

impl Tree<'_, '_> {
    /// Shows `path`'s row, then its folders' if its section is open.
    fn folder(&mut self, ui: &mut Ui, path: &VirtualPath) {
        let children = folders(self.files, path);
        let id = ui.make_persistent_id(("editor.content.tree", path.as_str()));
        let mut state = CollapsingState::load_with_default_open(ui.ctx(), id, path.is_root());
        let shown = &self.browser.folder;
        if self.browser.is_revealing && shown.is_within(path) && shown != path {
            state.set_open(true);
        }
        if children.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(ui.spacing().indent);
                self.row(ui, path);
            });
            return;
        }
        state.show_header(ui, |ui| self.row(ui, path)).body(|ui| {
            for child in &children {
                self.folder(ui, child);
            }
        });
    }

    /// Shows the row of the folder at `path`: a click opens it, items dropped on it go into it, a right click lists
    /// what can be done with it (only what can be added into the root).
    fn row(&mut self, ui: &mut Ui, path: &VirtualPath) {
        let name = if path.is_root() {
            ROOT_NAME
        } else {
            path.file_name()
        };
        let response = ui.selectable_label(self.browser.folder == *path, row_text(ui, name));
        drop_into(ui, &response, path, self.actions);
        if response.clicked() {
            self.browser.folder = path.clone();
            self.browser.selected.clear();
        }
        response.context_menu(|ui| {
            if path.is_root() {
                add_entries(ui, path, self.target);
                return;
            }
            let item = Item {
                path: path.clone(),
                kind: ItemKind::Folder,
            };
            let paths = [path.clone()];
            item_menu(ui, &item, &paths, self.browser, self.target, self.actions);
        });
    }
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
