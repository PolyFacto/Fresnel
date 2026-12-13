//! The content browser, the bottom panel: the game's content, every layer merged, organized as the developer wants.
//! The folders' tree on the left; above, a bar adding entries, the open folder's path, a search, filters by kind and
//! the tiles' size; the open folder's items as tiles, a thumbnail for sprites and prefabs, a glyph and a colored
//! strip for the others. A search or a filter shows the items of the folder's whole tree.
//!
//! A click selects an item (Ctrl toggles, Shift selects the tiles from the one clicked last, Ctrl+Shift adds them), a
//! double click opens it: a folder, a scene or a prefab in the editor, a script or another file in the system's application. The
//! folders opened are kept, to go back and forward through: the bar's arrows, the mouse's side buttons, Alt+← and
//! Alt+→. Dragging items onto a folder (a tile, the tree, the path)
//! moves them; dragging a prefab or a sprite into the scene view places it there. A right click on an item (a tile,
//! a folder of the tree) lists what can be done with it, on a folder or an empty area what can be added there; F2
//! renames, Delete deletes, with the pointer over the browser. What a change did shows above the tiles.

mod bar;
mod grid;
mod items;
mod menus;
mod tree;
mod visits;

use egui::{Area, Id, Key, Modifiers, Order, Panel, PointerButton, Ui, vec2};
use fresnel_assets::{VirtualFileSystem, VirtualPath};

use super::name_dialog::NameFor;
use super::{Action, Naming, PanelState};
use crate::content_ops::{ContentOp, ContentReport};
use crate::references::Move;
use crate::selection::SelectedSet;
use crate::thumbnails::Thumbnails;
pub(crate) use items::copy_name;
use items::{Item, ItemKind, Query};
use menus::MenuTarget;
use visits::{Step, Visits};

/// Width of the folders' tree at first, in points.
const TREE_WIDTH: f32 = 180.0;
/// How far from the pointer the name of what is dragged shows, in points.
const DRAG_LABEL_OFFSET: f32 = 16.0;

/// Items dragged out of the browser: moved when dropped on a folder, placed when dropped in the scene view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ContentDrag {
    /// The items dragged: the selection, if the item grabbed was in it.
    pub(crate) items: Vec<VirtualPath>,
    /// What dropping the item grabbed in the scene view places: a prefab, a sprite; `None` for another item.
    pub(crate) placeable: Option<VirtualPath>,
}

/// The deletion the developer is asked to confirm.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DeleteQuestion {
    pub(crate) paths: Vec<VirtualPath>,
    /// What still names them: scenes and prefabs, lines of scripts and other files.
    pub(crate) references: Vec<String>,
}

/// What the browser shows, kept between frames.
#[derive(Debug, Default)]
pub(crate) struct ContentBrowser {
    /// The folder shown.
    folder: VirtualPath,
    /// The folders shown before, and after once gone back.
    visits: Visits,
    selected: SelectedSet<VirtualPath>,
    /// Text the items' names must hold to show.
    search: String,
    /// The kinds of items shown while any is chosen.
    kinds: Vec<ItemKind>,
    /// Whether the tree opens the sections down to the folder shown: it was opened from elsewhere.
    is_revealing: bool,
    /// Whether the pointer was over the browser in the last frame: its keys are then the browser's.
    is_hovered: bool,
    /// What the last change to the content did, until closed.
    report: Option<ContentReport>,
    /// The deletion waiting for the developer's answer, if any.
    deleting: Option<DeleteQuestion>,
}

impl ContentBrowser {
    /// The folder shown: where new entries go.
    pub(crate) fn folder(&self) -> &VirtualPath {
        &self.folder
    }

    /// Whether the pointer was over the browser in the last frame: Delete deletes items then, not entities.
    pub(crate) fn is_hovered(&self) -> bool {
        self.is_hovered
    }

    /// Shows what a change to the content did, until the developer closes it.
    pub(crate) fn show_report(&mut self, report: ContentReport) {
        self.report = Some(report);
    }

    /// Asks the developer to confirm deleting `paths`, which `references` name.
    pub(crate) fn ask_delete(&mut self, paths: Vec<VirtualPath>, references: Vec<String>) {
        self.deleting = Some(DeleteQuestion { paths, references });
    }

    /// The deletion waiting for the developer's answer, if any.
    pub(crate) fn deleting_mut(&mut self) -> &mut Option<DeleteQuestion> {
        &mut self.deleting
    }

    /// Follows `moves` of entries of the content, made in order: the folder shown, the folders visited and the items
    /// selected keep showing, leading and selected where they went.
    pub(crate) fn follow_moves(&mut self, moves: &[Move]) {
        self.folder = followed(&self.folder, moves);
        let follow = |path: &VirtualPath| followed(path, moves);
        self.visits.follow(follow);
        self.selected.follow(follow);
    }

    /// Opens `folder`, its section of the tree opened down to it; Back returns to the folder shown before.
    fn open_folder(&mut self, folder: VirtualPath) {
        if folder != self.folder {
            let left = std::mem::replace(&mut self.folder, folder);
            self.visits.leave(left);
        }
        self.show_folder();
    }

    /// Opens the folder a `step` back or forward leads to, if any.
    fn step(&mut self, step: Step) {
        if let Some(folder) = self.visits.step(step, &self.folder) {
            self.folder = folder;
            self.show_folder();
        }
    }

    /// Shows the folder just opened: nothing selected, the tree opened down to it.
    fn show_folder(&mut self) {
        self.selected.clear();
        self.is_revealing = true;
    }

    /// Forgets what the content `files` no longer holds: the folder shown, the folders visited, the items selected.
    fn forget_missing(&mut self, files: &VirtualFileSystem) {
        if !files.exists(&self.folder) {
            self.folder = VirtualPath::ROOT;
        }
        let exists = |path: &VirtualPath| files.exists(path);
        self.visits.tidy(exists, &self.folder);
        self.selected.retain(exists);
    }

    /// The query of the items shown.
    fn query(&self) -> Query<'_> {
        Query {
            folder: &self.folder,
            search: &self.search,
            kinds: &self.kinds,
        }
    }
}

/// What the browser changes besides the world: itself, the thumbnails it asks for, the entry being named.
pub(super) type BrowserChanges<'a> = (
    &'a mut ContentBrowser,
    &'a mut Thumbnails,
    &'a mut Option<Naming>,
);

/// Shows the content browser in `ui`, the content of the world of `state`; `has_entities_selected` tells whether
/// the open scene's selected entities can make a prefab.
pub(super) fn show(
    ui: &mut Ui,
    state: &PanelState<'_>,
    (browser, thumbnails, naming): BrowserChanges<'_>,
    has_entities_selected: bool,
    actions: &mut Vec<Action>,
) {
    browser.is_hovered = ui.rect_contains_pointer(ui.max_rect());
    let Some(files) = state.world.resource::<VirtualFileSystem>() else {
        ui.weak("No content");
        return;
    };
    browser.forget_missing(files);
    let mut target = MenuTarget {
        naming,
        has_entities_selected,
    };
    bar::show(ui, browser, &mut target, actions);
    if let Some(report) = &browser.report
        && report_banner(ui, report)
    {
        browser.report = None;
    }
    Panel::left("editor.content.tree")
        .resizable(true)
        .default_size(TREE_WIDTH)
        .show(ui, |ui| {
            tree::show(ui, files, browser, &mut target, actions)
        });
    let shown = items::items(files, browser.query());
    let open_scene = state.document.scene().map(|(_, path)| path);
    let context = grid::GridContext {
        open_scene,
        thumbnails,
        target: &mut target,
    };
    grid::show(ui, &shown, browser, context, actions);
    if browser.is_hovered {
        steps(ui, browser);
        if !state.is_playing() {
            keys(ui, browser, target.naming, actions);
        }
    }
    drag_label(ui);
}

/// `path` once `moves` were made, in order.
fn followed(path: &VirtualPath, moves: &[Move]) -> VirtualPath {
    moves.iter().fold(path.clone(), |current, (from, to)| {
        current.moved(from, to).unwrap_or(current)
    })
}

/// Shows `report` above the tiles; returns whether the developer closed it.
fn report_banner(ui: &mut Ui, report: &ContentReport) -> bool {
    let mut is_closed = false;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            is_closed = ui.small_button("×").on_hover_text("Close").clicked();
            ui.vertical(|ui| {
                for line in report.lines() {
                    let is_problem = report.problems.contains(&line);
                    if is_problem {
                        ui.colored_label(ui.visuals().error_fg_color, line);
                    } else {
                        ui.label(line);
                    }
                }
            });
        });
    });
    is_closed
}

/// Goes back or forward through the folders visited, as the mouse's side buttons, Alt+← and Alt+→ ask.
fn steps(ui: &Ui, browser: &mut ContentBrowser) {
    let is_typing = ui.ctx().egui_wants_keyboard_input();
    for step in Step::ALL {
        let (button, key) = match step {
            Step::Back => (PointerButton::Extra1, Key::ArrowLeft),
            Step::Forward => (PointerButton::Extra2, Key::ArrowRight),
        };
        let is_asked = ui.input_mut(|input| {
            input.pointer.button_pressed(button)
                || (!is_typing && input.consume_key(Modifiers::ALT, key))
        });
        if is_asked {
            browser.step(step);
        }
    }
}

/// Answers the browser's keys: F2 renames the item selected, Delete deletes those selected.
fn keys(ui: &Ui, browser: &ContentBrowser, naming: &mut Option<Naming>, actions: &mut Vec<Action>) {
    if ui.ctx().egui_wants_keyboard_input() || browser.selected.is_empty() {
        return;
    }
    if ui.input(|input| input.key_pressed(Key::F2))
        && let [path] = browser.selected.iter().collect::<Vec<_>>()[..]
    {
        *naming = Some(Naming::new(NameFor::Rename(path.clone())));
    }
    if ui.input(|input| input.key_pressed(Key::Delete)) {
        actions.push(Action::AskDelete(
            browser.selected.iter().cloned().collect(),
        ));
    }
}

/// Shows beside the pointer what is being dragged out of the browser, if anything.
fn drag_label(ui: &Ui) {
    let Some(drag) = egui::DragAndDrop::payload::<ContentDrag>(ui.ctx()) else {
        return;
    };
    let Some(pointer) = ui.ctx().pointer_latest_pos() else {
        return;
    };
    let text = match drag.items.as_slice() {
        [one] => one.file_name().to_owned(),
        many => format!("{} items", many.len()),
    };
    Area::new(Id::unique("editor.content.drag"))
        .order(Order::Tooltip)
        .fixed_pos(pointer + vec2(DRAG_LABEL_OFFSET, DRAG_LABEL_OFFSET))
        .interactable(false)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| ui.label(text));
        });
}

/// Makes `response`, showing `folder`, a place to drop items dragged out of the browser: outlined while items that
/// can go into it hover it, moving them into it when dropped.
fn drop_into(ui: &Ui, response: &egui::Response, folder: &VirtualPath, actions: &mut Vec<Action>) {
    let Some(drag) = response.dnd_hover_payload::<ContentDrag>() else {
        return;
    };
    let moves = moves_into(&drag.items, folder);
    if moves.is_empty() {
        return;
    }
    ui.painter().rect_stroke(
        response.rect,
        ui.visuals().widgets.hovered.corner_radius,
        ui.visuals().selection.stroke,
        egui::StrokeKind::Inside,
    );
    if response.dnd_release_payload::<ContentDrag>().is_some() {
        actions.push(Action::Content(ContentOp::Move(moves)));
    }
}

/// The moves putting `items` into `folder`: none for those already in it, and none at all if `folder` lies inside
/// one of them.
fn moves_into(items: &[VirtualPath], folder: &VirtualPath) -> Vec<Move> {
    if items.iter().any(|item| folder.is_within(item)) {
        return Vec::new();
    }
    items
        .iter()
        .filter(|item| item.parent() != *folder)
        .filter_map(|item| Some((item.clone(), folder.join(item.file_name()).ok()?)))
        .collect()
}

/// What a double click on `item` does: a folder opens in the browser, a scene or a prefab in the editor, a sprite
/// nothing, any other file in the system's application for it.
fn open(item: &Item, browser: &mut ContentBrowser, actions: &mut Vec<Action>) {
    match item.kind {
        ItemKind::Folder => browser.open_folder(item.path.clone()),
        ItemKind::Scene | ItemKind::Prefab => actions.push(Action::Open(item.path.clone())),
        ItemKind::Sprite => {}
        ItemKind::Script | ItemKind::Other => {
            actions.push(Action::OpenInSystem(item.path.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selection::SelectMode;

    fn path(text: &str) -> VirtualPath {
        VirtualPath::new(text).expect("a valid test path")
    }

    #[test]
    fn a_menu_acts_on_the_selection_holding_its_item_or_on_the_item_alone() {
        let mut selected = SelectedSet::default();
        selected.apply(SelectMode::Replace, [path("a.scene.ron"), path("b")]);
        let acted_on = |item| menus::acted_on(&selected, &path(item));
        assert_eq!(acted_on("b"), [path("a.scene.ron"), path("b")]);
        assert_eq!(acted_on("c"), [path("c")]);
    }

    #[test]
    fn items_move_into_a_folder_unless_already_there_or_into_themselves() {
        let items = [path("sprites/cup"), path("pieces/tree")];
        assert_eq!(
            moves_into(&items, &path("pieces")),
            [(path("sprites/cup"), path("pieces/cup"))]
        );
        assert!(moves_into(&items, &path("sprites/cup/inner")).is_empty());
        assert_eq!(
            moves_into(&items, &VirtualPath::ROOT),
            [
                (path("sprites/cup"), path("cup")),
                (path("pieces/tree"), path("tree"))
            ]
        );
    }

    #[test]
    fn the_browser_follows_its_items_moves() {
        let mut browser = ContentBrowser::default();
        browser.open_folder(path("sprites/cup"));
        browser.open_folder(path("sprites/cup/frames"));
        browser
            .selected
            .apply(SelectMode::Replace, [path("sprites/cup/frames/a.png")]);
        browser.follow_moves(&[(path("sprites"), path("art/sprites"))]);
        assert_eq!(browser.folder(), &path("art/sprites/cup/frames"));
        assert!(
            browser
                .selected
                .contains(&path("art/sprites/cup/frames/a.png"))
        );
        browser.step(Step::Back);
        assert_eq!(browser.folder(), &path("art/sprites/cup"));
    }

    #[test]
    fn back_and_forward_open_the_folders_visited() {
        let mut browser = ContentBrowser::default();
        browser.open_folder(path("sprites"));
        browser.open_folder(path("prefabs"));
        browser.step(Step::Back);
        assert_eq!(browser.folder(), &path("sprites"));
        browser.step(Step::Forward);
        assert_eq!(browser.folder(), &path("prefabs"));
        browser.open_folder(path("prefabs"));
        browser.step(Step::Back);
        assert_eq!(
            browser.folder(),
            &path("sprites"),
            "opening it again is no visit"
        );
    }
}
