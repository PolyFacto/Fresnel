//! The menu bar: File (a new scene in the content browser's folder, open a scene of the content, save it, the project settings, quit), Edit (undo, redo; a new entity;
//! copy, duplicate, delete the selection, make a prefab of it in the content browser's folder) and View (frame the scene or the selection, the overlays and
//! the grid, the debug views), then the play bar. Opening, saving and editing wait for the game to stop.

use egui::{MenuBar, Ui};
use fresnel_assets::{VirtualFileSystem, VirtualPath};
use fresnel_render::DebugView;

use super::{Action, NameFor, Naming, PanelState, play_bar};
use crate::document::scene_paths;
use crate::new_files::NewFile;
use crate::play::PlayControls;
use crate::scene_view::{FrameRequest, SceneView};
use crate::selection::Selection;

/// What the menus change besides the world: the selection they act on, the scene view they frame, the play
/// controls, the new file being named.
type Menus<'a> = (
    &'a Selection,
    &'a mut SceneView,
    &'a mut PlayControls,
    &'a mut Option<Naming>,
);

/// Shows the menu bar in `ui`, the play bar after the menus; new files go into `folder`, the content browser's.
pub(super) fn show(
    ui: &mut Ui,
    state: &PanelState<'_>,
    (selection, scene_view, controls, naming): Menus<'_>,
    folder: &VirtualPath,
    actions: &mut Vec<Action>,
) {
    MenuBar::new().ui(ui, |ui| {
        ui.menu_button("File", |ui| file_menu(ui, state, (naming, folder), actions));
        ui.menu_button("Edit", |ui| {
            edit_menu(ui, state, (selection, naming, folder), actions);
        });
        ui.menu_button("View", |ui| {
            view_menu(ui, state, (selection, scene_view), actions);
        });
        ui.separator();
        play_bar::show(ui, state, controls, actions);
    });
}

fn file_menu(
    ui: &mut Ui,
    state: &PanelState<'_>,
    (naming, folder): (&mut Option<Naming>, &VirtualPath),
    actions: &mut Vec<Action>,
) {
    let is_editing = !state.is_playing();
    ui.add_enabled_ui(is_editing, |ui| {
        if ui.button("New scene…").clicked() {
            *naming = Some(Naming::new(NameFor::NewFile(
                NewFile::Scene,
                folder.clone(),
            )));
        }
        scene_items(ui, state, actions);
        ui.separator();
        let item = ui
            .add_enabled(
                state.has_project_file,
                egui::Button::new("Project settings…"),
            )
            .on_disabled_hover_text("This editor is given no project settings file");
        if item.clicked() {
            actions.push(Action::OpenProjectSettings);
        }
    });
    ui.separator();
    if ui.button("Quit").clicked() {
        actions.push(Action::Quit);
    }
}

/// The items opening and saving scenes.
fn scene_items(ui: &mut Ui, state: &PanelState<'_>, actions: &mut Vec<Action>) {
    ui.menu_button("Open scene", |ui| {
        let scenes = state
            .world
            .resource::<VirtualFileSystem>()
            .map(scene_paths)
            .unwrap_or_default();
        if scenes.is_empty() {
            ui.weak("No scene in the content");
        }
        for path in scenes {
            if ui.button(path.as_str()).clicked() {
                actions.push(Action::OpenScene(path));
            }
        }
    });
    let has_scene = state.document.scene().is_some();
    if ui
        .add_enabled(
            has_scene,
            egui::Button::new("Save scene").shortcut_text("Ctrl+S"),
        )
        .clicked()
    {
        actions.push(Action::SaveScene);
    }
}

fn edit_menu(
    ui: &mut Ui,
    state: &PanelState<'_>,
    (selection, naming, folder): (&Selection, &mut Option<Naming>, &VirtualPath),
    actions: &mut Vec<Action>,
) {
    let history = state.history;
    let is_editing = !state.is_playing();
    if ui
        .add_enabled(
            is_editing && history.can_undo(),
            egui::Button::new("Undo").shortcut_text("Ctrl+Z"),
        )
        .clicked()
    {
        actions.push(Action::Undo);
    }
    if ui
        .add_enabled(
            is_editing && history.can_redo(),
            egui::Button::new("Redo").shortcut_text("Ctrl+Y"),
        )
        .clicked()
    {
        actions.push(Action::Redo);
    }
    ui.separator();
    let has_scene = state.document.scene().is_some();
    if ui
        .add_enabled(
            is_editing && has_scene,
            egui::Button::new("New entity").shortcut_text("Ctrl+Shift+N"),
        )
        .clicked()
    {
        actions.push(Action::NewEntity);
    }
    ui.separator();
    let has_selection = is_editing && !selection.is_empty();
    for (label, shortcut, action) in [
        ("Copy", "Ctrl+C", Action::Copy),
        ("Duplicate", "Ctrl+D", Action::Duplicate),
        ("Delete", "Delete", Action::Delete),
    ] {
        let item = egui::Button::new(label).shortcut_text(shortcut);
        if ui.add_enabled(has_selection, item).clicked() {
            actions.push(action);
        }
    }
    ui.separator();
    if ui
        .add_enabled(has_selection, egui::Button::new("Make prefab…"))
        .clicked()
    {
        *naming = Some(Naming::new(NameFor::NewFile(
            NewFile::Prefab,
            folder.clone(),
        )));
    }
}

fn view_menu(
    ui: &mut Ui,
    state: &PanelState<'_>,
    (selection, scene_view): (&Selection, &mut SceneView),
    actions: &mut Vec<Action>,
) {
    let shown = state.debug_view;
    // The game's camera shows while it plays: there is no editor's camera to frame with.
    let is_editing = !state.is_playing();
    let has_selection = !selection.is_empty();
    let (scene_label, selection_label) = if has_selection {
        ("Frame scene", "Frame selection (F)")
    } else {
        ("Frame scene (F)", "Frame selection")
    };
    if ui
        .add_enabled(is_editing, egui::Button::new(scene_label))
        .clicked()
    {
        scene_view.request_frame(FrameRequest::Scene);
    }
    if ui
        .add_enabled(
            is_editing && has_selection,
            egui::Button::new(selection_label),
        )
        .clicked()
    {
        scene_view.request_frame(FrameRequest::Selection);
    }
    ui.separator();
    overlay_items(ui, is_editing, scene_view);
    ui.separator();
    ui.label("Show");
    for view in DebugView::ALL {
        if ui.radio(view == shown, view.name()).clicked() && view != shown {
            actions.push(Action::ShowDebugView(view));
        }
    }
}

/// The items turning the overlays of `scene_view` on and off, and its grid while `is_editing`: an aid to placing,
/// which the game does not need.
fn overlay_items(ui: &mut Ui, is_editing: bool, scene_view: &mut SceneView) {
    ui.label("Overlays");
    let overlays = scene_view.overlays_mut();
    ui.checkbox(&mut overlays.collision, "Collision");
    ui.checkbox(&mut overlays.triggers, "Trigger zones");
    ui.checkbox(&mut overlays.light_ranges, "Light ranges");
    let grid = scene_view.grid_mut();
    ui.add_enabled(is_editing, egui::Checkbox::new(&mut grid.is_shown, "Grid"));
}
