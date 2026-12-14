//! The editor as the window's host: egui sees the window's events first, lays out the panels each frame, and the
//! renderer draws the scene into the scene view and the panels around it (ADR 0065). The edits the panels ask for
//! are made here, and recorded in the open scene's history (ADR 0067): components changed, entities placed,
//! pasted, duplicated, made new, deleted (ADR 0069). The project settings are edited apart, saved to their own file (ADR
//! 0071). Play puts the game's app in place of the edited one, and the game hears
//! the pointer over the scene view (ADR 0068). The content browser's changes to the content are made in
//! `host/content.rs` (ADR 0074).

mod content;

use std::path::{Path, PathBuf};
use std::time::Duration;

use egui::{Context, Event, FullOutput, Id, PointerButton, RawInput, ViewportId, pos2};
use egui_winit::State;
use fresnel_app::App;
use fresnel_app::{Position, Turn};
use fresnel_assets::{
    Assets, BlankForm, Handle, PackSettings, PackedSprite, ProjectSettings, Scene, SceneComponent,
    SceneRegistry, SceneValue, ValueStep, VirtualFileSystem, VirtualPath, save_scene,
};
use fresnel_core::math::Vec2;
use fresnel_core::{error, info, warn};
use fresnel_ecs::{Entity, World};
use fresnel_platform::{GameArea, Host, HostFlow};
use fresnel_render::{AnimatedSprite, DebugView, Decal, Renderer, SceneSelection, UiFrame};
use winit::event::{ElementState, WindowEvent};
use winit::window::Window;

use crate::document::{Document, DocumentKind, PREFAB_EXTENSION};
use crate::group::Group;
use crate::hints::InspectorHints;
use crate::history::{Components, Edit, History, make};
use crate::new_files::{self, NewFile};
use crate::paint::fill_frame;
use crate::panels::{
    self, Action, AfterSaving, ContentBrowser, FrameRate, Naming, PanelChanges, PanelState,
    PlayState, UNSAVED_MARK, UnsavedAnswer,
};
use crate::play::{MakeGame, PlayControls, Playing, apply_volume};
use crate::prefab_light::PrefabLight;
use crate::preview::Preview;
use crate::references::Move;
use crate::scene_edits::{self, NewKind};
use crate::scene_entities::SceneEntities;
use crate::scene_view::{FrameRequest, Placement, SceneView};
use crate::selection::{SelectMode, Selection};
use crate::settings_edit::{
    PackEdit, PackedSpriteFiles, ProjectEdit, SettingsEdit, render_again_notice,
};
use crate::thumbnails::Thumbnails;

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
    /// The content browser, the bottom panel.
    browser: ContentBrowser,
    /// The thumbnails the content browser shows.
    thumbnails: Thumbnails,
    /// The entry of the content being named, if any.
    naming: Option<Naming>,
    /// The moves of entries of the content the open scene's entities follow at the next frame, once the assets
    /// followed them.
    moves_to_follow: Vec<Move>,
    /// The entities showing what is being placed.
    preview: Preview,
    /// The light a prefab open is shown under.
    prefab_light: PrefabLight,
    /// The game's project settings file, if the game's editor binary gives it.
    project_file: Option<PathBuf>,
    /// The project settings being edited, if they are.
    project: Option<ProjectEdit>,
    /// A sprite's pack settings being edited, if they are.
    pack: Option<PackEdit>,
    /// The system clipboard's text, read at the last right click, if it holds entities: what the right-click
    /// menus' Paste places. Read on a right click only, which may open such a menu: not every frame.
    pasteable: Option<String>,
}

impl EditorHost {
    /// The editor titled `title`, showing the scene through `scene_view`, its inspector refined by `hints`, playing
    /// the game `make_game` makes, if any, editing the project settings of `project_file`, if given.
    pub(crate) fn new(
        title: String,
        scene_view: SceneView,
        hints: InspectorHints,
        make_game: Option<MakeGame>,
        project_file: Option<PathBuf>,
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
            browser: ContentBrowser::default(),
            thumbnails: Thumbnails::default(),
            naming: None,
            moves_to_follow: Vec::new(),
            preview: Preview::default(),
            prefab_light: PrefabLight::default(),
            project_file,
            project: None,
            pack: None,
            pasteable: None,
        }
    }

    /// The interface's state: what the layout of the panels is saved from.
    pub(crate) fn context(&self) -> &Context {
        &self.context
    }

    /// Opens the scene, or the prefab, at `path` of the content of `world`, closing the document open and forgetting
    /// its history, and frames it once it appears. Nothing is selected.
    pub(crate) fn open_scene(&mut self, world: &mut World, path: VirtualPath) {
        self.stop_placing(world);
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
        if self.make_game.is_none() {
            warn!("this editor gives no game to play");
            return;
        }
        // A prefab is not a level: it does not play.
        if self.document.kind() != Some(DocumentKind::Scene) || self.playing.is_some() {
            return;
        }
        self.stop_placing(app.world_mut());
        let (Some(make), Some((scene, path))) = (&self.make_game, self.document.scene()) else {
            return;
        };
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
    fn lay_out(
        &mut self,
        world: &World,
        (debug_view, crowded_shadows): (DebugView, f32),
        input: RawInput,
    ) -> FullOutput {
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
            crowded_shadows,
            frame_rate: &self.frame_rate,
            history: &self.history,
            hints: &self.hints,
            waiting: self.waiting.as_ref(),
            play,
            has_project_file: self.project_file.is_some(),
            pasteable: self.pasteable.as_deref(),
        };
        let (selection, scene_view, controls, actions) = (
            &mut self.selection,
            &mut self.scene_view,
            &mut self.controls,
            &mut self.actions,
        );
        let (browser, thumbnails, naming, project, pack) = (
            &mut self.browser,
            &mut self.thumbnails,
            &mut self.naming,
            &mut self.project,
            &mut self.pack,
        );
        self.context.run_ui(input, |ui| {
            let changes = PanelChanges {
                selection: &mut *selection,
                scene_view: &mut *scene_view,
                controls: &mut *controls,
                browser: &mut *browser,
                thumbnails: &mut *thumbnails,
                naming: &mut *naming,
                project: &mut *project,
                pack: &mut *pack,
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
                Action::Open(path) => {
                    flow = self.unless_unsaved(world, AfterSaving::Open(path.clone()));
                }
                Action::Save => {
                    self.save(world);
                }
                Action::Edit(edit) => self.edit(world, edit),
                Action::StartPlacing(path) => self.start_placing(world, path),
                Action::Place => self.place(world),
                Action::Copy => self.copy(world),
                Action::Paste(text) => self.paste(world, text),
                Action::Duplicate => self.duplicate(world),
                Action::Delete => self.delete(world),
                Action::NewEntity => self.new_entity(world, NewKind::Entity),
                Action::NewLight(light) => self.new_entity(world, NewKind::Light(*light)),
                Action::NewVolume(volume) => self.new_entity(world, NewKind::Volume(*volume)),
                Action::NewFile(kind, path) => flow = self.new_file(world, *kind, path),
                Action::Content(op) => self.change_content(world, op),
                Action::AskDelete(paths) => self.ask_delete(world, paths.clone()),
                Action::OpenInSystem(path) => {
                    if let Err(problem) = new_files::open_in_system(world, path) {
                        error!("{problem}");
                    }
                }
                Action::ShowInSystem(path) => {
                    if let Err(problem) = new_files::show_in_system(world, path) {
                        error!("{problem}");
                    }
                }
                Action::Undo => {
                    if let Some((scene, _)) = self.document.scene() {
                        self.history.undo(world, scene);
                    }
                }
                Action::Redo => {
                    if let Some((scene, _)) = self.document.scene() {
                        self.history.redo(world, scene);
                    }
                }
                Action::OpenProjectSettings => self.open_project_settings(),
                Action::SaveProjectSettings => self.save_project_settings(),
                Action::OpenPackSettings(sprite) => self.open_pack_settings(world, *sprite),
                Action::SavePackSettings => self.save_pack_settings(),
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

    /// Saves the open document to its file; returns whether it was saved (or there was none to save). A prefab's
    /// thumbnail is made again: its first sprite may have changed.
    fn save(&mut self, world: &World) -> bool {
        let label = self.document.kind().map_or("", DocumentKind::label);
        match self.document.save(world) {
            Ok(saved) => {
                if let Some(path) = saved {
                    info!("{label} saved to `{}`", path.display());
                }
                if self.document.is_prefab() {
                    self.thumbnails.forget();
                }
                self.history.mark_saved();
                true
            }
            Err(problem) => {
                error!("{label} not saved: {problem}");
                false
            }
        }
    }

    /// Starts editing the project settings, as their file holds them; a file that cannot be read is logged.
    fn open_project_settings(&mut self) {
        let Some(path) = &self.project_file else {
            return;
        };
        match ProjectEdit::open(path) {
            Ok(edit) => self.project = Some(edit),
            Err(problem) => error!("{problem}"),
        }
    }

    /// Saves the project settings edited to their file, and stops editing them; what that means for the sprites is
    /// logged. A failure is logged, and they stay edited.
    fn save_project_settings(&mut self) {
        let Some(edit) = &mut self.project else {
            return;
        };
        match edit.save() {
            Ok(()) => {
                info!("project settings saved to `{}`", edit.path().display());
                warn!("{}", render_again_notice(edit.path()));
                self.project = None;
            }
            Err(problem) => error!("project settings not saved: {problem}"),
        }
    }

    /// Starts editing the pack settings of the model `sprite`, a packed sprite of `world`, was rendered from, as
    /// their file holds them (the defaults if there is none yet); a sprite whose model cannot be found, or
    /// settings that cannot be read, are logged.
    fn open_pack_settings(&mut self, world: &World, sprite: Handle<PackedSprite>) {
        let opened = self.packed_sprite_files(world, sprite).and_then(|files| {
            let path = PackSettings::path_of(&files.model);
            let settings = SettingsEdit::open(&path).map_err(|problem| problem.to_string())?;
            Ok(PackEdit {
                settings,
                sprite: files,
            })
        });
        match opened {
            Ok(edit) => self.pack = Some(edit),
            Err(problem) => error!("cannot edit the sprite's pack settings: {problem}"),
        }
    }

    /// Where `sprite`, a packed sprite of `world`, comes from and is packed to.
    fn packed_sprite_files(
        &self,
        world: &World,
        sprite: Handle<PackedSprite>,
    ) -> Result<PackedSpriteFiles, String> {
        let project_file = self.project_file.as_ref().ok_or(
            "the game's editor binary names no project settings file, which models are found from",
        )?;
        let sprites = world
            .resource::<Assets<PackedSprite>>()
            .ok_or("no packed sprite is loaded")?;
        let description = sprites.path(sprite).ok_or("the sprite is not loaded")?;
        let model = sprites
            .get(sprite)
            .ok_or_else(|| format!("`{description}` is not loaded"))?
            .model
            .as_deref()
            .ok_or_else(|| {
                format!("`{description}` does not name its model: render it and pack it again")
            })?;
        let content = world
            .resource::<VirtualFileSystem>()
            .ok_or("the editor has no content")?;
        let packed = content
            .open(description)
            .map_err(|problem| problem.to_string())?
            .physical_path()
            .parent()
            .expect("a description lies in its sprite's directory")
            .to_owned();
        let root = project_file.parent().unwrap_or(Path::new(""));
        Ok(PackedSpriteFiles {
            description: description.clone(),
            model: PackSettings::model_at(root, model),
            packed,
            project_file: project_file.clone(),
            project_directions: world
                .resource::<ProjectSettings>()
                .copied()
                .unwrap_or_default()
                .sprite_directions,
        })
    }

    /// Saves the pack settings edited to their file, and stops editing them; what that means for the sprite is
    /// logged. A failure is logged, and they stay edited.
    fn save_pack_settings(&mut self) {
        let Some(edit) = &mut self.pack else {
            return;
        };
        let notice = edit.sprite.changes_notice(&edit.settings);
        match edit.settings.save() {
            Ok(()) => {
                info!(
                    "pack settings saved to `{}`",
                    edit.settings.path().display()
                );
                warn!("{notice}");
                self.pack = None;
            }
            Err(problem) => error!("pack settings not saved: {problem}"),
        }
    }

    /// Makes `edit` in `world`, to the open scene, and records what was made in the history.
    fn edit(&mut self, world: &mut World, edit: &Edit) {
        if let Some((scene, _)) = self.document.scene() {
            self.history.record(make(world, scene, edit));
        }
    }

    /// Starts placing the prefab, or the packed sprite, described at `path` of the content of `world`.
    fn start_placing(&mut self, world: &mut World, path: &VirtualPath) {
        let group = if path.as_str().ends_with(PREFAB_EXTENSION) {
            read_prefab(world, path)
        } else {
            self.sprite_group(world, path)
        };
        match group {
            Ok(group) => {
                self.preview.clear(world);
                let placement = Placement::dragged(group, path.to_string());
                self.scene_view.start_placing(placement);
            }
            Err(problem) => error!("cannot place `{path}`: {problem}"),
        }
    }

    /// The group of one entity showing the packed sprite described at `path`, at the group's origin, not turned:
    /// playing its first animation, or laid as a decal (projected straight down) if it is a decal's image.
    fn sprite_group(&mut self, world: &World, path: &VirtualPath) -> Result<Group, String> {
        let (animation, is_decal) = self
            .thumbnails
            .sprite(path)
            .map(|thumbnail| (thumbnail.animation.clone(), thumbnail.is_decal))
            .ok_or("its description is still loading, or failed to load")?;
        let registry = world
            .resource::<SceneRegistry>()
            .ok_or("the game registered no scene component")?;
        let blank = |name: &'static str| -> Option<(&'static str, SceneValue)> {
            Some((name, registry.blank(name, BlankForm::Empty)?.ok()?))
        };
        let (shown, fields) = if is_decal {
            (Decal::NAME, vec![("sprite", path.to_string())])
        } else {
            (
                AnimatedSprite::NAME,
                vec![("sprite", path.to_string()), ("animation", animation)],
            )
        };
        let mut sprite = blank(shown).ok_or_else(|| format!("`{shown}` is not registered"))?;
        for (field, value) in fields {
            if let Some(target) = sprite.1.at_mut(&[ValueStep::Field(field)]) {
                *target = SceneValue::String(value);
            }
        }
        // A piece turns by quarters; a decal turns freely, by its aim.
        let turn = (!is_decal).then(|| blank(Turn::NAME)).flatten();
        let components: Components = [blank(Position::NAME), Some(sprite), turn]
            .into_iter()
            .flatten()
            .collect();
        Ok(Group::from_values(vec![fresnel_assets::EntityValues {
            number: 1,
            components,
        }]))
    }

    /// Starts placing `group`, called `name`, in place of what was being placed.
    fn place_group(&mut self, world: &mut World, group: Group, name: String) {
        self.preview.clear(world);
        self.scene_view.start_placing(Placement::new(group, name));
    }

    /// Stops placing, and takes the preview out of `world`.
    fn stop_placing(&mut self, world: &mut World) {
        self.scene_view.stop_placing();
        self.preview.clear(world);
    }

    /// Places what is being placed where it stands, in the open scene of `world`; selects what was placed. What
    /// was dragged out of the content browser is placed once.
    fn place(&mut self, world: &mut World) {
        let (Some((scene, _)), Some(placement)) =
            (self.document.scene(), self.scene_view.placement())
        else {
            return;
        };
        let is_dragged = placement.is_dragged;
        if let Some((edit, numbers)) = scene_edits::place(world, scene, placement) {
            self.edit(world, &edit);
            self.selection.apply(SelectMode::Replace, numbers);
        }
        if is_dragged {
            self.stop_placing(world);
        }
    }

    /// The group of the selected entities of `world`, if any; a problem is logged.
    fn selected_group(&self, world: &World) -> Option<Group> {
        match scene_edits::selected_group(world, &self.entities, &self.selection) {
            Ok(group) => group,
            Err(problem) => {
                error!("cannot copy the selection: {problem}");
                None
            }
        }
    }

    /// Copies the selected entities of `world` to the system's clipboard, as a prefab's text.
    fn copy(&self, world: &World) {
        let (Some(group), Some(registry)) = (
            self.selected_group(world),
            world.resource::<SceneRegistry>(),
        ) else {
            return;
        };
        match registry.write_entities(&group.to_values()) {
            Ok(text) => {
                info!("entities copied: {}", group.len());
                self.context.copy_text(text);
            }
            Err(problem) => error!("cannot copy the selection: {problem}"),
        }
    }

    /// Starts placing the entities of `text`, pasted, if it holds a prefab's; otherwise says so.
    fn paste(&mut self, world: &mut World, text: &str) {
        match pasted_group(world, text) {
            Some(group) => self.place_group(world, group, "the entities pasted".to_owned()),
            None => info!("the clipboard holds no entities to paste"),
        }
    }

    /// Starts placing a copy of the selected entities of `world`, from their height.
    fn duplicate(&mut self, world: &mut World) {
        let Some(group) = self.selected_group(world) else {
            return;
        };
        if let Some(origin) = group.origin() {
            self.scene_view.grid_mut().plane_m = origin.z;
        }
        self.place_group(world, group, "a copy of the selection".to_owned());
    }

    /// Makes a new entity of `kind` in the open scene of `world`, in place of what was being placed, and selects it:
    /// holding only a position at the center of the scene view, on the grid's plane, for the inspector to add its
    /// components; or a new light, lit, over that place; or a new volume standing there.
    fn new_entity(&mut self, world: &mut World, kind: NewKind) {
        let Some((scene, _)) = self.document.scene() else {
            return;
        };
        self.stop_placing(world);
        let at = self.scene_view.center_place();
        match scene_edits::new_of_kind(world, scene, at, kind) {
            Ok((edit, number)) => {
                self.edit(world, &edit);
                self.selection.apply(SelectMode::Replace, [number]);
            }
            Err(problem) => error!("cannot make a new entity: {problem}"),
        }
    }

    /// Deletes the selected entities of `world`.
    fn delete(&mut self, world: &mut World) {
        match scene_edits::delete(world, &self.entities, &self.selection) {
            Ok(edit) => {
                self.edit(world, &edit);
                self.selection.clear();
            }
            Err(problem) => error!("cannot delete the selection: {problem}"),
        }
    }

    /// Adds a file of `kind` at `path` of the content of `world`: a new scene or an empty prefab, then opened, or a
    /// prefab of the selected entities.
    fn new_file(&mut self, world: &mut World, kind: NewFile, path: &VirtualPath) -> HostFlow {
        let text = match kind {
            NewFile::Scene | NewFile::EmptyPrefab => Ok(Vec::new()),
            NewFile::PrefabOfSelection => self
                .selected_group(world)
                .map(|group| group.to_values())
                .ok_or_else(|| "nothing is selected".to_owned()),
        }
        .and_then(|entities| {
            let registry = world
                .resource::<SceneRegistry>()
                .ok_or("the game registered no scene component")?;
            registry
                .write_entities(&entities)
                .map_err(|problem| problem.to_string())
        });
        let written = text.and_then(|text| new_files::write(world, path, &text));
        match written {
            Ok(physical) => {
                info!(
                    "{} `{path}` written to `{}`",
                    kind.label(),
                    physical.display()
                );
                self.thumbnails.forget();
                if kind.is_opened() {
                    return self.unless_unsaved(world, AfterSaving::Open(path.clone()));
                }
            }
            Err(problem) => error!("cannot make the {} `{path}`: {problem}", kind.label()),
        }
        HostFlow::Continue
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
            self.history.reapply_unsaved(world, scene);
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
            self.scene_view.lend_camera(app.world_mut());
            self.follow_moves_in_world(app.world_mut());
            self.follow_reloads(app.world_mut());
            self.thumbnails.update(app.world_mut());
            let lighting = self
                .document
                .is_prefab()
                .then(|| self.scene_view.prefab_lighting());
            self.prefab_light
                .follow(app.world_mut(), lighting, &self.entities);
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
        if !is_playing && is_right_click(&egui_input) {
            self.pasteable = input
                .clipboard_text()
                .filter(|text| pasted_group(app.world(), text).is_some());
        }
        let shown = (renderer.debug_view(), renderer.crowded_shadows());
        let mut output = self.lay_out(app.world(), shown, egui_input);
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
        // The game shows as it plays: nothing outlined, no grid.
        let selection = if is_playing {
            SceneSelection::default()
        } else {
            SceneSelection {
                selected: outlined(&mut self.outlined, &self.selection, &self.entities),
                pick: self.scene_view.take_pick(),
                grid: self.scene_view.grid_lines(),
            }
        };
        renderer.render_ui(
            app.world(),
            self.scene_view.panel(),
            &selection,
            &self.frame,
        )?;
        let flow = self.apply_actions(app, renderer);
        if self.playing.is_none() {
            self.preview
                .follow(app.world_mut(), self.scene_view.placement());
        }
        self.follow_gestures();
        self.update_title(window);
        Ok(flow)
    }
}

/// The group of the prefab at `path` of the content of `world`.
///
/// # Errors
///
/// Why it cannot be read: not in the content, not a prefab's form, a component that cannot be read.
fn read_prefab(world: &World, path: &VirtualPath) -> Result<Group, String> {
    let files = world
        .resource::<fresnel_assets::VirtualFileSystem>()
        .ok_or("the game gave the editor no content")?;
    let registry = world
        .resource::<SceneRegistry>()
        .ok_or("the game registered no scene component")?;
    let text = files.read(path).map_err(|problem| problem.to_string())?;
    registry
        .read_entities(&text)
        .map(Group::from_values)
        .map_err(|problems| {
            problems
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; ")
        })
}

/// The entities of `text`, pasted, if it holds a prefab's form with entities the game's components make.
fn pasted_group(world: &World, text: &str) -> Option<Group> {
    let entities = world
        .resource::<SceneRegistry>()?
        .read_entities(text.as_bytes())
        .ok()?;
    (!entities.is_empty()).then(|| Group::from_values(entities))
}

/// Whether `input` holds a right click: a press of the secondary button, which may open a menu.
fn is_right_click(input: &RawInput) -> bool {
    input.events.iter().any(|event| {
        matches!(
            event,
            Event::PointerButton {
                button: PointerButton::Secondary,
                pressed: true,
                ..
            }
        )
    })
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::scene_world;

    #[test]
    fn only_entities_the_game_reads_are_pasted() {
        let (world, _) = scene_world("(entities: {})", |_| {});
        let group = pasted_group(&world, "(entities: { 1: (Height: 2) })");
        assert_eq!(group.map(|group| group.len()), Some(1));
        assert!(
            pasted_group(&world, "(entities: {})").is_none(),
            "nothing to paste"
        );
        assert!(pasted_group(&world, "some text").is_none());
        assert!(pasted_group(&world, "(entities: { 1: (Unknown: 2) })").is_none());
    }

    #[test]
    fn a_right_click_is_a_press_of_the_secondary_button() {
        let press = |button, pressed| RawInput {
            events: vec![Event::PointerButton {
                pos: pos2(0.0, 0.0),
                button,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }],
            ..RawInput::default()
        };
        assert!(is_right_click(&press(PointerButton::Secondary, true)));
        assert!(!is_right_click(&press(PointerButton::Secondary, false)));
        assert!(!is_right_click(&press(PointerButton::Primary, true)));
    }
}
