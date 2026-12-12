//! The editor as the window's host: egui sees the window's events first, lays out the panels each frame, and the
//! renderer draws the scene into the scene view and the panels around it (ADR 0065). The edits the panels ask for
//! are made here, and recorded in the open scene's history (ADR 0067). Play puts the game's app in place of the
//! edited one, and the game hears the pointer over the scene view (ADR 0068).

use std::time::Duration;

use egui::{Context, FullOutput, Id, RawInput, ViewportId, pos2};
use egui_winit::State;
use fresnel_app::App;
use fresnel_assets::{Assets, Scene, VirtualPath, remove_component, save_scene, set_component};
use fresnel_core::math::Vec2;
use fresnel_core::{error, info, warn};
use fresnel_ecs::{Entity, World};
use fresnel_platform::{GameArea, Host, HostFlow};
use fresnel_render::{DebugView, Renderer, SceneSelection, UiFrame};
use winit::event::{ElementState, WindowEvent};
use winit::window::Window;

use crate::document::Document;
use crate::hints::InspectorHints;
use crate::history::{Edit, History};
use crate::paint::fill_frame;
use crate::panels::{
    self, Action, AfterSaving, FrameRate, PanelChanges, PanelState, PlayState, UNSAVED_MARK,
    UnsavedAnswer,
};
use crate::play::{MakeGame, PlayControls, Playing, apply_volume};
use crate::scene_entities::SceneEntities;
use crate::scene_view::{FrameRequest, SceneView};
use crate::selection::Selection;

/// The editor around the app: its interface, the scene it edits and its history, what is selected of it, the
/// scene view, and the game played.
pub(crate) struct EditorHost {
    /// The game's editor's name: the window's title, after the open scene's.
    title: String,
    /// The window's title as last set.
    shown_title: String,
    context: Context,
    /// The window's events as egui's input, once the window is open.
    input: Option<State>,
    /// Kept from frame to frame, for its memory.
    frame: UiFrame,
    document: Document,
    history: History,
    hints: InspectorHints,
    /// How many reloads of scenes were seen: the open scene's file reloading makes its unsaved edits again.
    reloads_seen: usize,
    /// The widget typed in last frame: when another one is, or none, the gesture going on ends.
    focused: Option<Id>,
    /// What waits for the answer about the scene's unsaved changes.
    waiting: Option<AfterSaving>,
    /// The open scene's entities, gathered each frame.
    entities: SceneEntities,
    selection: Selection,
    /// The selected entities the renderer outlines, kept from frame to frame.
    outlined: Vec<Entity>,
    scene_view: SceneView,
    frame_rate: FrameRate,
    /// What the developer asked for in the frame, kept for its memory.
    actions: Vec<Action>,
    /// How the game is made for Play, if the game's editor binary gives it.
    make_game: Option<MakeGame>,
    /// The game being played, and the edited app set aside.
    playing: Option<Playing>,
    controls: PlayControls,
    /// Where the cursor is in the window, in physical pixels, while it is in.
    cursor: Option<Vec2>,
}

impl EditorHost {
    /// The editor titled `title`, showing the scene through `scene_view`, its inspector refined by `hints`, playing
    /// the game `make_game` makes, if any.
    pub(crate) fn new(
        title: String,
        scene_view: SceneView,
        hints: InspectorHints,
        make_game: Option<MakeGame>,
    ) -> Self {
        Self {
            shown_title: title.clone(),
            title,
            context: Context::default(),
            input: None,
            frame: UiFrame::new(),
            document: Document::default(),
            history: History::default(),
            hints,
            reloads_seen: 0,
            focused: None,
            waiting: None,
            entities: SceneEntities::default(),
            selection: Selection::default(),
            outlined: Vec::new(),
            scene_view,
            frame_rate: FrameRate::default(),
            actions: Vec::new(),
            make_game,
            playing: None,
            controls: PlayControls::default(),
            cursor: None,
        }
    }

    /// The interface's state: what the layout of the panels is saved from.
    pub(crate) fn context(&self) -> &Context {
        &self.context
    }

    /// Opens the scene at `path` of the content of `world`, closing the one open and forgetting its history, and
    /// frames it once it appears. Nothing is selected.
    pub(crate) fn open_scene(&mut self, world: &mut World, path: VirtualPath) {
        self.document.open(world, path);
        self.history.clear();
        self.reloads_seen = world
            .resource::<Assets<Scene>>()
            .map_or(0, |scenes| scenes.reloaded().len());
        self.selection.clear();
        self.scene_view.request_frame(FrameRequest::Scene);
    }

    /// Plays the open scene, as edited in `app`, in the game, which takes the edited app's place.
    fn play(&mut self, app: &mut App) {
        let Some(make) = &self.make_game else {
            warn!("this editor gives no game to play");
            return;
        };
        let Some((scene, path)) = self.document.scene() else {
            return;
        };
        if self.playing.is_some() {
            return;
        }
        let started = save_scene(app.world(), scene)
            .map_err(|problem| problem.to_string())
            .and_then(|text| {
                Playing::start(app, make, &text).map_err(|problem| problem.to_string())
            });
        match started {
            Ok(playing) => {
                info!("playing `{path}`");
                self.history.end_gesture();
                self.playing = Some(playing);
            }
            Err(problem) => error!("cannot play `{path}`: {problem}"),
        }
    }

    /// Stops the game, if it plays: the edited app is back in `app`.
    pub(crate) fn stop(&mut self, app: &mut App) {
        if let Some(playing) = self.playing.take() {
            playing.stop(app);
            info!("game stopped");
        }
    }

    /// Whether the game hears the pointer: over the scene view, where no other layer of the interface (a menu, a
    /// dialog) covers it.
    fn is_pointer_over_game(&self) -> bool {
        let (Some(cursor), Some(area), Some(layer)) =
            (self.cursor, self.scene_view.area(), self.scene_view.layer())
        else {
            return false;
        };
        let (min, max) = (area.min.as_vec2(), (area.min + area.size).as_vec2());
        let is_inside = cursor.cmpge(min).all() && cursor.cmplt(max).all();
        let point = cursor / self.context.pixels_per_point();
        is_inside && self.context.layer_id_at(pos2(point.x, point.y)) == Some(layer)
    }

    /// Lays out the frame's interface with egui's `input`; returns egui's output.
    fn lay_out(&mut self, world: &World, debug_view: DebugView, input: RawInput) -> FullOutput {
        let play = match (&self.playing, &self.make_game) {
            (Some(_), _) => PlayState::Playing,
            (None, Some(_)) => PlayState::Stopped,
            (None, None) => PlayState::NoGame,
        };
        let state = PanelState {
            world,
            document: &self.document,
            entities: &self.entities,
            debug_view,
            frame_rate: &self.frame_rate,
            history: &self.history,
            hints: &self.hints,
            waiting: self.waiting.as_ref(),
            play,
        };
        let (selection, scene_view, controls, actions) = (
            &mut self.selection,
            &mut self.scene_view,
            &mut self.controls,
            &mut self.actions,
        );
        self.context.run_ui(input, |ui| {
            let changes = PanelChanges {
                selection: &mut *selection,
                scene_view: &mut *scene_view,
                controls: &mut *controls,
                actions: &mut *actions,
            };
            panels::show(ui, &state, changes);
        })
    }

    /// Applies what the developer asked for in the frame; returns whether the editor keeps running. What edits,
    /// saves or closes stops the game first: the edited app is then back in `app`.
    fn apply_actions(&mut self, app: &mut App, renderer: &mut Renderer) -> HostFlow {
        let mut flow = HostFlow::Continue;
        let actions = std::mem::take(&mut self.actions);
        for action in &actions {
            match action {
                Action::Play => {
                    self.play(app);
                    continue;
                }
                Action::ShowDebugView(view) => {
                    renderer.set_debug_view(*view);
                    continue;
                }
                _ => self.stop(app),
            }
            let world = app.world_mut();
            match action {
                Action::OpenScene(path) => {
                    flow = self.unless_unsaved(world, AfterSaving::Open(path.clone()));
                }
                Action::SaveScene => {
                    self.save(world);
                }
                Action::Edit(edit) => self.edit(world, edit),
                Action::Undo => {
                    self.history.undo(world, &self.entities);
                }
                Action::Redo => {
                    self.history.redo(world, &self.entities);
                }
                Action::AnswerUnsaved(answer) => flow = self.answer(world, *answer),
                Action::Quit => flow = self.unless_unsaved(world, AfterSaving::Quit),
                Action::Play | Action::ShowDebugView(_) | Action::Stop => {}
            }
            if flow == HostFlow::Exit {
                break;
            }
        }
        self.actions = actions;
        self.actions.clear();
        flow
    }

    /// Does what `then` says, unless the scene has unsaved changes: the developer is then asked first.
    fn unless_unsaved(&mut self, world: &mut World, then: AfterSaving) -> HostFlow {
        if self.history.is_dirty() {
            self.waiting = Some(then);
            HostFlow::Continue
        } else {
            self.go_on(world, then)
        }
    }

    /// Does what waited for the answer about unsaved changes, as `answer` says.
    fn answer(&mut self, world: &mut World, answer: UnsavedAnswer) -> HostFlow {
        let Some(waiting) = self.waiting.take() else {
            return HostFlow::Continue;
        };
        match answer {
            UnsavedAnswer::Save if self.save(world) => self.go_on(world, waiting),
            UnsavedAnswer::Discard => self.go_on(world, waiting),
            UnsavedAnswer::Save | UnsavedAnswer::Cancel => HostFlow::Continue,
        }
    }

    fn go_on(&mut self, world: &mut World, then: AfterSaving) -> HostFlow {
        match then {
            AfterSaving::Quit => HostFlow::Exit,
            AfterSaving::Open(path) => {
                self.open_scene(world, path);
                HostFlow::Continue
            }
        }
    }

    /// Saves the open scene to its file; returns whether it was saved (or there was none to save).
    fn save(&mut self, world: &World) -> bool {
        match self.document.save(world) {
            Ok(saved) => {
                if let Some(path) = saved {
                    info!("scene saved to `{}`", path.display());
                }
                self.history.mark_saved();
                true
            }
            Err(problem) => {
                error!("scene not saved: {problem}");
                false
            }
        }
    }

    /// Makes `edit` in `world`, and records the changes made in the history.
    fn edit(&mut self, world: &mut World, edit: &Edit) {
        let mut made = Vec::with_capacity(edit.changes.len());
        for change in &edit.changes {
            let Some(entity) = self.entities.entity(change.number) else {
                continue;
            };
            let result = match &change.after {
                Some(value) => set_component(world, entity, change.component, value),
                None => remove_component(world, entity, change.component),
            };
            match result {
                Ok(()) => made.push(change.clone()),
                Err(problem) => error!(
                    "cannot change `{}` of entity {}: {problem}",
                    change.component, change.number
                ),
            }
        }
        self.history.record(made, edit.target.clone());
    }

    /// Makes the unsaved edits again if the open scene's file reloaded in `world` since the last frame: saved by
    /// the editor, which reloads it as saved, or changed by another tool.
    fn follow_reloads(&mut self, world: &mut World) {
        let Some((scene, _)) = self.document.scene() else {
            return;
        };
        let Some(scenes) = world.resource::<Assets<Scene>>() else {
            return;
        };
        let reloaded = scenes.reloaded();
        let is_reloaded = reloaded
            .get(self.reloads_seen..)
            .is_some_and(|new| new.contains(&scene));
        self.reloads_seen = reloaded.len();
        if is_reloaded {
            self.history.reapply_unsaved(world, &self.entities);
        }
    }

    /// Ends the gesture going on in the history once the pointer is released, or another field is typed in.
    fn follow_gestures(&mut self) {
        let is_released = self.context.input(|input| input.pointer.any_released());
        let focused = self.context.memory(egui::Memory::focused);
        if is_released || focused != self.focused {
            self.history.end_gesture();
        }
        self.focused = focused;
    }

    /// Titles `window` with the open scene, marked while it has unsaved changes, and the editor's name.
    fn update_title(&mut self, window: &Window) {
        let title = match self.document.scene() {
            Some((_, path)) if self.history.is_dirty() => {
                format!("{path} {UNSAVED_MARK} — {}", self.title)
            }
            Some((_, path)) => format!("{path} — {}", self.title),
            None => self.title.clone(),
        };
        if title != self.shown_title {
            window.set_title(&title);
            self.shown_title = title;
        }
    }
}

impl Host for EditorHost {
    fn open(&mut self, window: &Window, renderer: &Renderer) {
        self.input = Some(State::new(
            self.context.clone(),
            ViewportId::ROOT,
            window,
            // Physical pixels per point: the window's scale factor, `f32` enough for any screen.
            Some(window.scale_factor() as f32),
            window.theme(),
            usize::try_from(renderer.max_image_side()).ok(),
        ));
    }

    /// While the game plays, it follows the cursor wherever it goes, hears every button released, and the
    /// presses and the wheel over the scene view; the keys when no text field is typed in, as while editing.
    fn window_event(&mut self, window: &Window, event: &WindowEvent) -> bool {
        let Some(input) = &mut self.input else {
            return false;
        };
        let is_used = input.on_window_event(window, event).consumed;
        match event {
            // Sub-pixel precision is all a cursor needs: `f32` keeps it on any screen.
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = Some(Vec2::new(position.x as f32, position.y as f32));
            }
            WindowEvent::CursorLeft { .. } => self.cursor = None,
            _ => {}
        }
        if self.playing.is_none() {
            return is_used;
        }
        match event {
            WindowEvent::CursorMoved { .. }
            | WindowEvent::CursorLeft { .. }
            | WindowEvent::MouseInput {
                state: ElementState::Released,
                ..
            } => false,
            WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } => {
                !self.is_pointer_over_game()
            }
            _ => is_used,
        }
    }

    fn game_area(&self) -> Option<GameArea> {
        self.scene_view.area()
    }

    /// Records the real frame time shown; slows the game down, steps it or stands it still as the play controls
    /// say.
    fn game_time(&mut self, real: Duration) -> Duration {
        self.frame_rate.record(real.as_secs_f32());
        match &mut self.playing {
            Some(playing) => playing.game_time(&mut self.controls, real),
            None => real,
        }
    }

    fn close_requested(&mut self) -> bool {
        if self.history.is_dirty() {
            self.waiting = Some(AfterSaving::Quit);
            false
        } else {
            true
        }
    }

    fn render(
        &mut self,
        window: &Window,
        app: &mut App,
        renderer: &mut Renderer,
    ) -> Result<HostFlow, fresnel_render::Error> {
        if self.input.is_none() {
            return Ok(HostFlow::Continue);
        }
        let scene = match &self.playing {
            Some(playing) => Some(playing.scene()),
            None => self.document.scene().map(|(scene, _)| scene),
        };
        self.entities.gather(app.world(), scene);
        let is_playing = self.playing.is_some();
        if is_playing {
            apply_volume(app.world_mut(), &self.controls);
        } else {
            self.follow_reloads(app.world_mut());
        }
        let Some(input) = &mut self.input else {
            return Ok(HostFlow::Continue);
        };
        // A pick asked for just before Play arrives while playing: dropped.
        if let Some(picked) = renderer.take_picked()
            && !is_playing
        {
            self.scene_view
                .receive_pick(&picked, &self.entities, &mut self.selection);
        }
        let egui_input = input.take_egui_input(window);
        let mut output = self.lay_out(app.world(), renderer.debug_view(), egui_input);
        if let Some(input) = &mut self.input {
            input.handle_platform_output(window, output.platform_output);
        }
        let primitives = self
            .context
            .tessellate(output.shapes, output.pixels_per_point);
        fill_frame(
            &mut self.frame,
            &output.textures_delta,
            &primitives,
            output.pixels_per_point,
        );
        // Handed to the frame: egui checks, in debug builds, that no texture change is dropped unseen.
        output.textures_delta.clear();
        // The game shows as it plays: nothing outlined.
        let selection = if is_playing {
            SceneSelection::default()
        } else {
            SceneSelection {
                selected: outlined(&mut self.outlined, &self.selection, &self.entities),
                pick: self.scene_view.take_pick(),
            }
        };
        renderer.render_ui(
            app.world(),
            self.scene_view.panel(),
            &selection,
            &self.frame,
        )?;
        let flow = self.apply_actions(app, renderer);
        self.follow_gestures();
        self.update_title(window);
        Ok(flow)
    }
}

/// Sets `outlined` to the entities of `selection` among `entities`, which the renderer outlines; returns them.
fn outlined<'a>(
    outlined: &'a mut Vec<Entity>,
    selection: &Selection,
    entities: &SceneEntities,
) -> &'a [Entity] {
    outlined.clear();
    outlined.extend(
        selection
            .numbers()
            .filter_map(|number| entities.entity(number)),
    );
    outlined
}
