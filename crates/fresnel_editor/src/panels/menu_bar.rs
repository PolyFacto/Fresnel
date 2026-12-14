//! The menu bar: File (a new scene in the content browser's folder, open a scene of the content, save the scene or
//! the prefab open, the project settings, quit), Edit (undo, redo; a new entity;
//! copy, duplicate, delete the selection, make a prefab of it in the content browser's folder) and View (frame the scene or the selection, the overlays and
//! the grid, the light a prefab open is shown under, the debug views), then the play bar. Opening, saving and editing wait for the game to stop.

use egui::{MenuBar, Ui};
use fresnel_assets::{VirtualFileSystem, VirtualPath};
use fresnel_render::DebugView;

use super::entity_menu::{self, EDIT_MENU, EntityTarget};
use super::{Action, NameFor, Naming, PanelState, play_bar};
use crate::document::{DocumentKind, scene_paths};
use crate::new_files::NewFile;
use crate::play::PlayControls;
use crate::prefab_light::PrefabLighting;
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

/// The items opening scenes, and saving the open scene or prefab.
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
                actions.push(Action::Open(path));
            }
        }
    });
    let save = match state.document.kind() {
        Some(DocumentKind::Prefab) => "Save prefab",
        Some(DocumentKind::Scene) | None => "Save scene",
    };
    if ui
        .add_enabled(
            state.document.kind().is_some(),
            egui::Button::new(save).shortcut_text("Ctrl+S"),
        )
        .clicked()
    {
        actions.push(Action::Save);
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
    let target = EntityTarget {
        selection,
        folder,
        naming,
    };
    entity_menu::show(ui, state, EDIT_MENU, target, actions);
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
    prefab_lighting_items(ui, is_editing && state.document.is_prefab(), scene_view);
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
    ui.checkbox(&mut overlays.volumes, "Volumes");
    ui.checkbox(&mut overlays.lights, "Lights");
    let grid = scene_view.grid_mut();
    ui.add_enabled(is_editing, egui::Checkbox::new(&mut grid.is_shown, "Grid"));
}

/// The items choosing the light a prefab open alone is shown under, while `is_shown`: a prefab open, edited.
fn prefab_lighting_items(ui: &mut Ui, is_shown: bool, scene_view: &mut SceneView) {
    ui.label("Prefab lighting")
        .on_hover_text("The light a prefab is shown under while it is open: it is never saved");
    ui.add_enabled_ui(is_shown, |ui| {
        let lighting = scene_view.prefab_lighting_mut();
        for choice in PrefabLighting::ALL {
            ui.radio_value(lighting, choice, choice.name());
        }
    });
}
