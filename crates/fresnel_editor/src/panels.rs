//! The editor's panels around the scene view, laid out once per frame: the menu bar and its play bar, the tool bar
//! (the grid, what is being placed), the status bar, the entity list, the inspector and the content browser; the
//! editor's shortcuts; the question asked before unsaved changes are lost, the one naming an entry of the content,
//! the one confirming a deletion, the project settings and a sprite's pack settings. Panels read the world; what changes it comes back as
//! [`Action`]s, applied once the frame's interface is laid out. The selection and the play controls, the editor's and not the world's, they
//! change directly.
//!
//! While the game plays, the panels show the game's world: the played scene's entities, their values live. Nothing
//! is edited then: the inspector and the content browser are read-only, and the menus' edits off.

mod content_browser;
mod delete_dialog;
mod entity_list;
mod entity_menu;
mod inspector;
mod menu_bar;
mod name_dialog;
mod play_bar;
mod settings_dialog;
mod status_bar;
mod tool_bar;
mod unsaved_dialog;

use egui::{CentralPanel, Event, Frame, Key, KeyboardShortcut, Modifiers, Panel, ScrollArea, Ui};
use fresnel_assets::{Handle, PackedSprite, VirtualPath};
use fresnel_ecs::World;
use fresnel_render::DebugView;

use crate::content_ops::ContentOp;
use crate::document::Document;
use crate::hints::InspectorHints;
use crate::history::{Edit, History};
use crate::new_files::NewFile;
use crate::new_lights::NewLight;
use crate::new_volumes::NewVolume;
use crate::play::PlayControls;
use crate::scene_entities::SceneEntities;
use crate::scene_view::SceneView;
use crate::selection::Selection;
use crate::settings_edit::{PackEdit, ProjectEdit};
use crate::thumbnails::Thumbnails;
pub(crate) use content_browser::{ContentBrowser, ContentDrag};
pub(crate) use name_dialog::{NameFor, Naming};
pub(crate) use status_bar::{FrameRate, UNSAVED_MARK};

/// Width of the side panels at first, in points.
const SIDE_PANEL_WIDTH: f32 = 240.0;
/// Height of the content browser at first, in points.
const CONTENT_BROWSER_HEIGHT: f32 = 220.0;
/// Saves the open scene.
const SAVE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
/// Undoes the last edit.
const UNDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
/// Redoes the last edit undone.
const REDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Y);
/// Redoes the last edit undone, as other tools do it too.
const REDO_SHIFTED: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z);
/// Places a copy of the selected entities.
const DUPLICATE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::D);
/// Makes a new entity, holding only a position, and selects it.
const NEW_ENTITY: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::N);
/// Deletes the selected entities.
const DELETE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::Delete);
/// Turns the grid's snapping on or off.
const SNAP: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::G);

/// What the developer asked for in a frame's interface, applied once it is laid out.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Action {
    /// Opens the scene, or the prefab, at this path of the content, closing the document open, once its changes
    /// are saved or dropped.
    Open(VirtualPath),
    /// Saves the open scene, or prefab, to its file.
    Save,
    /// Changes the open scene's entities, and records it in the history.
    Edit(Edit),
    /// Starts placing the prefab, or the packed sprite, described at this path of the content, dragged out of the
    /// content browser: it is placed where it is dropped in the scene view.
    StartPlacing(VirtualPath),
    /// Places what is being placed where it stands.
    Place,
    /// Copies the selected entities to the system's clipboard, as a prefab's text.
    Copy,
    /// Places the entities of this text, a prefab's, as pasted from the clipboard.
    Paste(String),
    /// Places a copy of the selected entities.
    Duplicate,
    /// Deletes the selected entities.
    Delete,
    /// Makes a new entity in the open scene, holding only a position at the center of the scene view, and selects
    /// it.
    NewEntity,
    /// Makes a new entity in the open scene holding a light of this kind, lit, over the center of the scene view,
    /// and selects it.
    NewLight(NewLight),
    /// Makes a new entity in the open scene holding a volume of this kind, standing on the grid's plane at the
    /// center of the scene view (a global one standing nowhere), and selects it.
    NewVolume(NewVolume),
    /// Adds a file of this kind at this path of the content: a scene or an empty prefab, opened then, or a prefab
    /// of the selected entities.
    NewFile(NewFile, VirtualPath),
    /// Changes the content: a folder made, entries moved, renamed, duplicated or deleted.
    Content(ContentOp),
    /// Asks the developer to confirm deleting these entries of the content.
    AskDelete(Vec<VirtualPath>),
    /// Opens this file of the content in the system's application for it: a script in a text editor.
    OpenInSystem(VirtualPath),
    /// Shows this entry of the content in the system's file manager.
    ShowInSystem(VirtualPath),
    /// Undoes the last edit.
    Undo,
    /// Redoes the last edit undone.
    Redo,
    /// Answers the question asked before unsaved changes are lost.
    AnswerUnsaved(UnsavedAnswer),
    /// Shows this view of the scene: the picture, or a debug view.
    ShowDebugView(DebugView),
    /// Plays the open scene, as edited, in the game.
    Play,
    /// Stops the game, back to the scene as edited.
    Stop,
    /// Starts editing the game's project settings, as their file holds them.
    OpenProjectSettings,
    /// Saves the project settings edited to their file.
    SaveProjectSettings,
    /// Starts editing the pack settings of the model this packed sprite was rendered from, as their file holds
    /// them.
    OpenPackSettings(Handle<PackedSprite>),
    /// Saves the pack settings edited to their file.
    SavePackSettings,
    /// Closes the editor, once the scene's changes are saved or dropped.
    Quit,
}

/// What waits for the developer to say whether the open scene's unsaved changes are saved first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum AfterSaving {
    /// Closing the editor.
    Quit,
    /// Opening this scene, or prefab.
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
    /// The edited world, or the game's while it plays.
    pub(crate) world: &'a World,
    pub(crate) document: &'a Document,
    /// The open scene's entities, or the played scene's while the game plays.
    pub(crate) entities: &'a SceneEntities,
    pub(crate) debug_view: DebugView,
    /// The share of the scene view where too many lights casting shadows meet
    /// ([`Renderer::crowded_shadows`](fresnel_render::Renderer::crowded_shadows)).
    pub(crate) crowded_shadows: f32,
    pub(crate) frame_rate: &'a FrameRate,
    /// The open scene's edits.
    pub(crate) history: &'a History,
    pub(crate) hints: &'a InspectorHints,
    /// What waits for the answer about unsaved changes, if anything.
    pub(crate) waiting: Option<&'a AfterSaving>,
    pub(crate) play: PlayState,
    /// Whether the game's editor binary gives its project settings file, which the editor can then edit, and
    /// which the paths of the sprites' models start from.
    pub(crate) has_project_file: bool,
    /// The system clipboard's text, read at the last right click, if it holds entities: what the menus' Paste
    /// places.
    pub(crate) pasteable: Option<&'a str>,
}

/// Where Play stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlayState {
    /// The game's editor binary gives no game to play.
    NoGame,
    /// Editing: the open scene can be played.
    Stopped,
    /// The game plays.
    Playing,
}

/// What the panels change in a frame, besides the world: the selection, the scene view, the play controls, the
/// content browser and the thumbnails it asks for, the entry being named, the project settings or a sprite's pack
/// settings edited, and what the developer asked for.
pub(crate) struct PanelChanges<'a> {
    pub(crate) selection: &'a mut Selection,
    pub(crate) scene_view: &'a mut SceneView,
    pub(crate) controls: &'a mut PlayControls,
    pub(crate) browser: &'a mut ContentBrowser,
    pub(crate) thumbnails: &'a mut Thumbnails,
    pub(crate) naming: &'a mut Option<Naming>,
    pub(crate) project: &'a mut Option<ProjectEdit>,
    pub(crate) pack: &'a mut Option<PackEdit>,
    pub(crate) actions: &'a mut Vec<Action>,
}

/// Lays out the panels around the scene view in `ui`, the whole window, showing `state`, and applies what the
/// developer does to `changes`.
pub(crate) fn show(ui: &mut Ui, state: &PanelState<'_>, changes: PanelChanges<'_>) {
    let PanelChanges {
        selection,
        scene_view,
        controls,
        browser,
        thumbnails,
        naming,
        project,
        pack,
        actions,
    } = changes;
    play_bar::shortcuts(ui, state, controls, actions);
    if !state.is_playing() {
        shortcuts(ui, scene_view, browser.is_hovered(), actions);
    }
    if let Some(waiting) = state.waiting {
        unsaved_dialog::show(ui, state.document, waiting, actions);
    }
    name_dialog::show(ui, state.world, naming, actions);
    delete_dialog::show(ui, browser.deleting_mut(), actions);
    settings_dialog::show_project(ui, project, actions);
    settings_dialog::show_pack(ui, pack, actions);
    // Outer panels first: each takes its side of what is left.
    Panel::top("editor.menu_bar").show(ui, |ui| {
        let menus = (&*selection, &mut *scene_view, &mut *controls, &mut *naming);
        menu_bar::show(ui, state, menus, browser.folder(), actions);
    });
    if !state.is_playing() {
        Panel::top("editor.tool_bar").show(ui, |ui| tool_bar::show(ui, scene_view));
    }
    Panel::bottom("editor.status_bar").show(ui, |ui| status_bar::show(ui, state, controls));
    if !(state.is_playing() && controls.is_maximized) {
        let browsing = (&mut *browser, &mut *thumbnails, &mut *naming);
        side_panels(ui, state, (selection, scene_view), browsing, actions);
    }
    CentralPanel::default()
        .frame(Frame::NONE)
        .show(ui, |ui| scene_view.show(ui, state, selection, actions));
}

impl PanelState<'_> {
    /// Whether the game plays.
    pub(crate) fn is_playing(&self) -> bool {
        self.play == PlayState::Playing
    }
}

/// Lays out the entity list, the inspector and the content browser in `ui`; the last two are read-only while the
/// game plays.
fn side_panels(
    ui: &mut Ui,
    state: &PanelState<'_>,
    (selection, scene_view): (&mut Selection, &mut SceneView),
    browsing: content_browser::BrowserChanges<'_>,
    actions: &mut Vec<Action>,
) {
    let is_editing = !state.is_playing();
    let (browser, thumbnails, naming) = browsing;
    Panel::left("editor.entities")
        .resizable(true)
        .default_size(SIDE_PANEL_WIDTH)
        .show(ui, |ui| {
            filled(ui, |ui| {
                let listing = (
                    &mut *selection,
                    &mut *scene_view,
                    &mut *naming,
                    browser.folder(),
                );
                entity_list::show(ui, state, listing, actions);
            });
        });
    Panel::right("editor.inspector")
        .resizable(true)
        .default_size(SIDE_PANEL_WIDTH)
        .show(ui, |ui| {
            filled(ui, |ui| {
                ui.add_enabled_ui(is_editing, |ui| {
                    inspector::show(ui, state, selection, actions);
                });
            });
        });
    let has_entities_selected = !selection.is_empty();
    // The browser scrolls its tree and its tiles apart.
    Panel::bottom("editor.content")
        .resizable(true)
        .default_size(CONTENT_BROWSER_HEIGHT)
        .show(ui, |ui| {
            ui.add_enabled_ui(is_editing, |ui| {
                let browsing = (&mut *browser, &mut *thumbnails, &mut *naming);
                content_browser::show(ui, state, browsing, has_entities_selected, actions);
            });
        });
}

/// Answers the editing shortcuts: Ctrl+S saves; unless a text field is being typed in, which has its own, Ctrl+Z
/// undoes, Ctrl+Y (or Ctrl+Shift+Z) redoes, Ctrl+C copies the selection, Ctrl+V pastes, Ctrl+D duplicates, Delete
/// deletes (unless `is_browsing`: the pointer over the content browser, whose items it deletes), Ctrl+Shift+N makes
/// a new entity, G turns the grid's snapping of `scene_view` on or off.
fn shortcuts(ui: &Ui, scene_view: &mut SceneView, is_browsing: bool, actions: &mut Vec<Action>) {
    if ui.input_mut(|input| input.consume_shortcut(&SAVE)) {
        actions.push(Action::Save);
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
        } else if input.consume_shortcut(&DUPLICATE) {
            Some(Action::Duplicate)
        } else if !is_browsing && input.consume_shortcut(&DELETE) {
            Some(Action::Delete)
        } else if input.consume_shortcut(&NEW_ENTITY) {
            Some(Action::NewEntity)
        } else {
            None
        }
    });
    actions.extend(action);
    if ui.input_mut(|input| input.consume_shortcut(&SNAP)) {
        let grid = scene_view.grid_mut();
        grid.snaps = !grid.snaps;
    }
    // The window's events turn Ctrl+C and Ctrl+V into copying and pasting, the clipboard's text with it.
    ui.input(|input| {
        for event in &input.events {
            match event {
                Event::Copy => actions.push(Action::Copy),
                Event::Paste(text) => actions.push(Action::Paste(text.clone())),
                _ => {}
            }
        }
    });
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
    use crate::scene_view::GridSettings;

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
            crowded_shadows: 0.0,
            frame_rate: &frame_rate,
            history: &history,
            hints: &hints,
            waiting: None,
            play: PlayState::Stopped,
            has_project_file: false,
            pasteable: None,
        };
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, WINDOW)),
            events,
            ..RawInput::default()
        };
        let (mut selection, mut actions) = (Selection::default(), Vec::new());
        let mut controls = PlayControls::default();
        let (mut thumbnails, mut naming) = (Thumbnails::default(), None);
        let mut browser = ContentBrowser::default();
        let (mut project, mut pack) = (None, None);
        let mut output = context.run_ui(input, |ui| {
            let changes = PanelChanges {
                selection: &mut selection,
                scene_view: &mut *scene_view,
                controls: &mut controls,
                browser: &mut browser,
                thumbnails: &mut thumbnails,
                naming: &mut naming,
                project: &mut project,
                pack: &mut pack,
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
        let mut scene_view = SceneView::new(Camera::default(), GridSettings::default());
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
