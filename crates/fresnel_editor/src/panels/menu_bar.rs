//! The menu bar: File (open a scene of the content, save it, quit) and View (frame the scene, the debug views).

use egui::{MenuBar, Ui};
use fresnel_assets::VirtualFileSystem;
use fresnel_render::DebugView;

use super::{Action, PanelState};
use crate::document::scene_paths;
use crate::scene_view::SceneView;

/// Shows the menu bar in `ui`.
pub(super) fn show(
    ui: &mut Ui,
    state: &PanelState<'_>,
    scene_view: &mut SceneView,
    actions: &mut Vec<Action>,
) {
    MenuBar::new().ui(ui, |ui| {
        ui.menu_button("File", |ui| file_menu(ui, state, actions));
        ui.menu_button("View", |ui| {
            view_menu(ui, state.debug_view, scene_view, actions)
        });
    });
}

fn file_menu(ui: &mut Ui, state: &PanelState<'_>, actions: &mut Vec<Action>) {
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
        .add_enabled(has_scene, egui::Button::new("Save scene"))
        .clicked()
    {
        actions.push(Action::SaveScene);
    }
    ui.separator();
    if ui.button("Quit").clicked() {
        actions.push(Action::Quit);
    }
}

fn view_menu(ui: &mut Ui, shown: DebugView, scene_view: &mut SceneView, actions: &mut Vec<Action>) {
    if ui.button("Frame scene (F)").clicked() {
        scene_view.request_frame();
    }
    ui.separator();
    ui.label("Show");
    for view in DebugView::ALL {
        if ui.radio(view == shown, view.name()).clicked() && view != shown {
            actions.push(Action::ShowDebugView(view));
        }
    }
}
