//! The editor's panels around the scene view, laid out once per frame: the menu bar, the status bar, the entity
//! list, the inspector and the asset browser. Panels read the world; what changes it comes back as [`Action`]s,
//! applied once the frame's interface is laid out.

mod asset_browser;
mod entity_list;
mod inspector;
mod menu_bar;
mod status_bar;

use egui::{CentralPanel, Frame, Panel, Ui};
use fresnel_assets::VirtualPath;
use fresnel_ecs::World;
use fresnel_render::DebugView;

use crate::document::Document;
use crate::scene_view::SceneView;
pub(crate) use status_bar::FrameRate;

/// Width of the side panels at first, in points.
const SIDE_PANEL_WIDTH: f32 = 240.0;
/// Height of the asset browser at first, in points.
const ASSET_BROWSER_HEIGHT: f32 = 180.0;

/// What the developer asked for in a frame's interface, applied once it is laid out.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Action {
    /// Opens the scene at this path of the content, closing the one open.
    OpenScene(VirtualPath),
    /// Saves the open scene to its file.
    SaveScene,
    /// Shows this view of the scene: the picture, or a debug view.
    ShowDebugView(DebugView),
    /// Closes the editor.
    Quit,
}

/// What the panels show in a frame.
pub(crate) struct PanelState<'a> {
    pub(crate) world: &'a World,
    pub(crate) document: &'a Document,
    pub(crate) debug_view: DebugView,
    pub(crate) frame_rate: &'a FrameRate,
}

/// Lays out the panels around the scene view in `ui`, the whole window, and adds what the developer asked for to
/// `actions`.
pub(crate) fn show(
    ui: &mut Ui,
    state: &PanelState<'_>,
    scene_view: &mut SceneView,
    actions: &mut Vec<Action>,
) {
    // Outer panels first: each takes its side of what is left.
    Panel::top("editor.menu_bar").show(ui, |ui| {
        menu_bar::show(ui, state, scene_view, actions);
    });
    Panel::bottom("editor.status_bar").show(ui, |ui| status_bar::show(ui, state));
    Panel::left("editor.entities")
        .resizable(true)
        .default_size(SIDE_PANEL_WIDTH)
        .show(ui, |ui| entity_list::show(ui, state));
    Panel::right("editor.inspector")
        .resizable(true)
        .default_size(SIDE_PANEL_WIDTH)
        .show(ui, inspector::show);
    Panel::bottom("editor.assets")
        .resizable(true)
        .default_size(ASSET_BROWSER_HEIGHT)
        .show(ui, |ui| asset_browser::show(ui, state.world, actions));
    CentralPanel::default()
        .frame(Frame::NONE)
        .show(ui, |ui| scene_view.show(ui, state.world, state.document));
}
