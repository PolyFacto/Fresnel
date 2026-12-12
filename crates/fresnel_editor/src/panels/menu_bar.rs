//! The menu bar: File (open a scene of the content, save it, quit), Edit (undo, redo) and View (frame the scene or
//! the selection, the debug views), then the play bar. Opening, saving and editing wait for the game to stop.

use egui::{MenuBar, Ui};
use fresnel_assets::VirtualFileSystem;
use fresnel_render::DebugView;

use super::{Action, PanelState, play_bar};
use crate::document::scene_paths;
use crate::play::PlayControls;
use crate::scene_view::{FrameRequest, SceneView};
use crate::selection::Selection;

/// Shows the menu bar in `ui`, the play bar after the menus.
pub(super) fn show(
    ui: &mut Ui,
    state: &PanelState<'_>,
    (selection, scene_view, controls): (&Selection, &mut SceneView, &mut PlayControls),
    actions: &mut Vec<Action>,
) {
    MenuBar::new().ui(ui, |ui| {
        ui.menu_button("File", |ui| file_menu(ui, state, actions));
        ui.menu_button("Edit", |ui| edit_menu(ui, state, actions));
        ui.menu_button("View", |ui| {
            view_menu(ui, state, (selection, scene_view), actions);
        });
        ui.separator();
        play_bar::show(ui, state, controls, actions);
    });
}

fn file_menu(ui: &mut Ui, state: &PanelState<'_>, actions: &mut Vec<Action>) {
    let is_editing = !state.is_playing();
    ui.add_enabled_ui(is_editing, |ui| {
        scene_items(ui, state, actions);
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

fn edit_menu(ui: &mut Ui, state: &PanelState<'_>, actions: &mut Vec<Action>) {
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
    ui.label("Show");
    for view in DebugView::ALL {
        if ui.radio(view == shown, view.name()).clicked() && view != shown {
            actions.push(Action::ShowDebugView(view));
        }
    }
}
