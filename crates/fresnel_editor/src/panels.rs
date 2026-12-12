//! The editor's panels around the scene view, laid out once per frame: the menu bar, the status bar, the entity
//! list, the inspector and the asset browser; the editor's shortcuts; the question asked before unsaved changes
//! are lost. Panels read the world; what changes it comes back as [`Action`]s, applied once the frame's interface
//! is laid out. The selection, the editor's and not the world's, they change directly.

mod asset_browser;
mod entity_list;
mod inspector;
mod menu_bar;
mod status_bar;
mod unsaved_dialog;

use egui::{CentralPanel, Frame, Key, KeyboardShortcut, Modifiers, Panel, ScrollArea, Ui};
use fresnel_assets::VirtualPath;
use fresnel_ecs::World;
use fresnel_render::DebugView;

use crate::document::Document;
use crate::hints::InspectorHints;
use crate::history::{Edit, History};
use crate::scene_entities::SceneEntities;
use crate::scene_view::SceneView;
use crate::selection::Selection;
pub(crate) use status_bar::{FrameRate, UNSAVED_MARK};

/// Width of the side panels at first, in points.
const SIDE_PANEL_WIDTH: f32 = 240.0;
/// Height of the asset browser at first, in points.
const ASSET_BROWSER_HEIGHT: f32 = 180.0;
/// Saves the open scene.
const SAVE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
/// Undoes the last edit.
const UNDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
/// Redoes the last edit undone.
const REDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Y);
/// Redoes the last edit undone, as other tools do it too.
const REDO_SHIFTED: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z);

/// What the developer asked for in a frame's interface, applied once it is laid out.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Action {
    /// Opens the scene at this path of the content, closing the one open, once its changes are saved or
    /// dropped.
    OpenScene(VirtualPath),
    /// Saves the open scene to its file.
    SaveScene,
    /// Changes components of the open scene's entities, and records it in the history.
    Edit(Edit),
    /// Undoes the last edit.
    Undo,
    /// Redoes the last edit undone.
    Redo,
    /// Answers the question asked before unsaved changes are lost.
    AnswerUnsaved(UnsavedAnswer),
    /// Shows this view of the scene: the picture, or a debug view.
    ShowDebugView(DebugView),
    /// Closes the editor, once the scene's changes are saved or dropped.
    Quit,
}

/// What waits for the developer to say whether the open scene's unsaved changes are saved first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum AfterSaving {
    /// Closing the editor.
    Quit,
    /// Opening this scene.
    Open(VirtualPath),
}

/// What the developer answers when unsaved changes would be lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UnsavedAnswer {
    /// Save them, then go on.
    Save,
    /// Drop them, and go on.
    Discard,
    /// Go back to editing.
    Cancel,
}

/// What the panels show in a frame.
pub(crate) struct PanelState<'a> {
    pub(crate) world: &'a World,
    pub(crate) document: &'a Document,
    /// The open scene's entities.
    pub(crate) entities: &'a SceneEntities,
    pub(crate) debug_view: DebugView,
    pub(crate) frame_rate: &'a FrameRate,
    /// The open scene's edits.
    pub(crate) history: &'a History,
    pub(crate) hints: &'a InspectorHints,
    /// What waits for the answer about unsaved changes, if anything.
    pub(crate) waiting: Option<&'a AfterSaving>,
}

/// What the panels change in a frame, besides the world: the selection, the scene view, and what the developer
/// asked for.
pub(crate) struct PanelChanges<'a> {
    pub(crate) selection: &'a mut Selection,
    pub(crate) scene_view: &'a mut SceneView,
    pub(crate) actions: &'a mut Vec<Action>,
}

/// Lays out the panels around the scene view in `ui`, the whole window, showing `state`, and applies what the
/// developer does to `changes`.
pub(crate) fn show(ui: &mut Ui, state: &PanelState<'_>, changes: PanelChanges<'_>) {
    let PanelChanges {
        selection,
        scene_view,
        actions,
    } = changes;
    shortcuts(ui, actions);
    if let Some(waiting) = state.waiting {
        unsaved_dialog::show(ui, state.document, waiting, actions);
    }
    // Outer panels first: each takes its side of what is left.
    Panel::top("editor.menu_bar").show(ui, |ui| {
        menu_bar::show(ui, state, (selection, scene_view), actions);
    });
    Panel::bottom("editor.status_bar").show(ui, |ui| status_bar::show(ui, state));
    Panel::left("editor.entities")
        .resizable(true)
        .default_size(SIDE_PANEL_WIDTH)
        .show(ui, |ui| {
            filled(ui, |ui| entity_list::show(ui, state, selection, scene_view));
        });
    Panel::right("editor.inspector")
        .resizable(true)
        .default_size(SIDE_PANEL_WIDTH)
        .show(ui, |ui| {
            filled(ui, |ui| inspector::show(ui, state, selection, actions));
        });
    Panel::bottom("editor.assets")
        .resizable(true)
        .default_size(ASSET_BROWSER_HEIGHT)
        .show(ui, |ui| {
            filled(ui, |ui| asset_browser::show(ui, state.world, actions));
        });
    CentralPanel::default()
        .frame(Frame::NONE)
        .show(ui, |ui| scene_view.show(ui, state, selection));
}

/// Answers the editor's shortcuts: Ctrl+S saves, Ctrl+Z undoes, Ctrl+Y (or Ctrl+Shift+Z) redoes, unless a text field
/// is being typed in: it undoes its own typing.
fn shortcuts(ui: &Ui, actions: &mut Vec<Action>) {
    if ui.input_mut(|input| input.consume_shortcut(&SAVE)) {
        actions.push(Action::SaveScene);
    }
    if ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    // Ctrl+Z also matches Ctrl+Shift+Z: the latter first.
    let action = ui.input_mut(|input| {
        if input.consume_shortcut(&REDO_SHIFTED) || input.consume_shortcut(&REDO) {
            Some(Action::Redo)
        } else if input.consume_shortcut(&UNDO) {
            Some(Action::Undo)
        } else {
            None
        }
    });
    actions.extend(action);
}

/// Shows `contents` in the whole of a resizable panel, scrolled when they outgrow it. A panel keeps the size of what
/// it holds when a resize ends: contents narrower than the panel would shrink it back.
fn filled(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    ScrollArea::both().auto_shrink(false).show(ui, contents);
}

#[cfg(test)]
mod tests {
    use egui::{Context, Event, PointerButton, Pos2, RawInput, Rect, Vec2, pos2};
    use fresnel_render::Camera;

    use super::*;

    /// The window the panels are laid out in, in points.
    const WINDOW: Vec2 = Vec2::new(1600.0, 900.0);
    /// Height of the panels' row, where the pointer grabs the entity list's edge.
    const ROW_Y: f32 = 450.0;
    /// Where the pointer drags the entity list's edge to.
    const DRAGGED_EDGE_X: f32 = 400.0;
    /// Largest difference accepted on a panel's edge: points are rounded to the pixel.
    const EDGE_TOLERANCE: f32 = 1.0;

    /// Lays the panels out once with `events`; returns the scene view's width, in points.
    fn frame(context: &Context, scene_view: &mut SceneView, events: Vec<Event>) -> f32 {
        let world = World::new();
        let document = Document::default();
        let entities = SceneEntities::default();
        let frame_rate = FrameRate::default();
        let history = History::default();
        let hints = InspectorHints::default();
        let state = PanelState {
            world: &world,
            document: &document,
            entities: &entities,
            debug_view: DebugView::Picture,
            frame_rate: &frame_rate,
            history: &history,
            hints: &hints,
            waiting: None,
        };
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, WINDOW)),
            events,
            ..RawInput::default()
        };
        let (mut selection, mut actions) = (Selection::default(), Vec::new());
        let mut output = context.run_ui(input, |ui| {
            let changes = PanelChanges {
                selection: &mut selection,
                scene_view: &mut *scene_view,
                actions: &mut actions,
            };
            show(ui, &state, changes);
        });
        output.textures_delta.clear();
        let panel = scene_view.panel().expect("the scene view has an area");
        f32::from(u16::try_from(panel.size.x).expect("a window's width"))
    }

    fn button(position: Pos2, is_pressed: bool) -> Event {
        Event::PointerButton {
            pos: position,
            button: PointerButton::Primary,
            pressed: is_pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn panels_open_at_their_default_size_and_keep_the_size_they_are_dragged_to() {
        let context = Context::default();
        let mut scene_view = SceneView::new(Camera::default());
        let opened = frame(&context, &mut scene_view, Vec::new());
        assert!((opened - (WINDOW.x - 2.0 * SIDE_PANEL_WIDTH)).abs() <= EDGE_TOLERANCE);

        let edge = pos2(SIDE_PANEL_WIDTH, ROW_Y);
        let dragged = pos2(DRAGGED_EDGE_X, ROW_Y);
        frame(&context, &mut scene_view, vec![Event::PointerMoved(edge)]);
        frame(&context, &mut scene_view, vec![button(edge, true)]);
        frame(
            &context,
            &mut scene_view,
            vec![Event::PointerMoved(dragged)],
        );
        frame(&context, &mut scene_view, vec![button(dragged, false)]);
        let released = frame(&context, &mut scene_view, Vec::new());
        assert!(
            (released - (WINDOW.x - DRAGGED_EDGE_X - SIDE_PANEL_WIDTH)).abs() <= EDGE_TOLERANCE
        );
    }
}
