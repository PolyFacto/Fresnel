//! Editor of the Fresnel engine: a library each game builds its own editor binary with (ADR 0065), never shipped to
//! players.
//!
//! A game's editor binary makes the app as the game does (its content, its project settings, its components known
//! to scene files, the look of its scenes), gives the editor how to make the game for Play
//! ([`EditorSettings::game`]), then hands the app to [`run`]: a window opens with the scene in the central
//! panel, drawn by the real renderer through the editor's own camera, and the editor's panels around it, drawn with
//! egui by the engine's painter.
//!
//! ```no_run
//! use fresnel_app::{App, AppSettings};
//! use fresnel_assets::VirtualPath;
//! use fresnel_editor::EditorSettings;
//! use fresnel_jobs::JobSystem;
//!
//! let jobs = JobSystem::new()?;
//! let mut app = App::new(AppSettings::new(0));
//! // .. the game's content, project settings and scene components, as the game adds them ..
//! let mut settings = EditorSettings::new("My game editor", "target/editor/layout.ron");
//! settings.scene = Some(VirtualPath::new("scenes/level.scene.ron")?);
//! fresnel_editor::run(&mut app, &jobs, settings)?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! What the editor shows:
//!
//! - **The scene view**, the central panel: the open scene, lit, as the game draws it. Dragging with the middle
//!   button moves the view, the wheel zooms towards the cursor, F frames the selection or the scene (as the View
//!   menu does). The View menu turns on overlays drawn for the whole scene, the selection's brighter: the static
//!   world's collision colored by surface, the trigger zones, the point lights' reaches, the grid. A click selects what the cursor shows, through the sprites' transparency (Ctrl toggles, Shift
//!   adds), a drag with the left button selects what shows within a box, Escape selects nothing; the selection is
//!   outlined. Entities that draw nothing (lights, trigger zones, points) have icons, picked as sprites are. A
//!   prefab or a sprite dragged out of the content browser follows the cursor on the ground, on a grid, and is
//!   placed where it is dropped (R turns it); a handle over the selection raises it (ADR 0069).
//! - **The menu bar**: File makes a new scene, opens a scene of the content, saves it back to its file (Ctrl+S),
//!   edits the game's project settings ([`EditorSettings::project_file`]) and quits; Edit undoes (Ctrl+Z) and redoes (Ctrl+Y) the edits, makes a new entity (Ctrl+Shift+N), copies (Ctrl+C), duplicates (Ctrl+D) and
//!   deletes the selected entities, and makes a prefab of them; Ctrl+V pastes entities copied in any scene. View
//!   frames the scene, turns the overlays on and off, and shows the picture or one of the renderer's debug views
//!   (a layer of the G-buffer, the light alone...).
//! - **The tool bar**: the grid (shown, snapping with G, its cell and height step from [`EditorSettings::grid`]),
//!   the height of the plane things are placed on, and what is being placed.
//! - **The play bar**: Play (Ctrl+P) plays the scene as edited in the game, in the scene view, and Stop puts it back
//!   as it was; Pause (Ctrl+Shift+P), Step (Ctrl+Alt+P, one tick), the game's speed, the volume of its sounds, the
//!   scene view maximized while playing. While playing, the panels show the game's entities live, read-only, and the
//!   overlays show over the game.
//! - **The entity list** (each entity by number, what it is and its tags, filtered by text; it shares the scene
//!   view's selection, and a double click frames an entity), the **inspector** (the selected entities' components,
//!   each field edited with a widget picked from its value and refined by [`InspectorHints`]; components added and
//!   removed) and the **content browser** (the content's folders as a tree, the open folder's items as tiles with
//!   thumbnails, searched and filtered by kind; folders made, items renamed, moved by dragging, duplicated and
//!   deleted in every layer holding them, the scenes and prefabs naming a moved path rewritten, ADR 0074), each panel
//!   resizable; the layout is saved when the editor closes and read back when it opens.
//! - **The project settings**: the game's `project.ron` edited in a panel, each setting checked as loading checks
//!   it, saved as the file is written by hand. Any change warns that every sprite must be rendered again: the
//!   settings describe how the sprites were made, and are read when the game and the editor open (ADR 0071).
//! - **The status bar**: the open scene, marked while it has unsaved changes, and the frame time. Unsaved changes
//!   are asked about before closing the editor or opening another scene.
//!
//! The editor is always a development build: the content reloads as its files change (a scene saved by hand
//! changes in the view), and the debug views are available. In edit mode, the game's own systems do not run: the
//! app shows the scene, the engine's presentation systems prepare it. Play runs them in an app of the game's own,
//! made by [`EditorSettings::game`], in place of the edited app until Stop (ADR 0068).
//!
//! Design notes: `docs/editor.md`.

#![forbid(unsafe_code)]

mod content_ops;
mod document;
mod editor_camera;
mod entity_summary;
mod group;
mod hints;
mod history;
mod host;
mod icons;
mod layout;
mod new_files;
mod new_lights;
mod new_volumes;
mod paint;
mod panels;
mod play;
mod prefab_light;
mod preview;
mod references;
mod saved_values;
mod scene_edits;
mod scene_entities;
mod scene_view;
mod selection;
mod settings_edit;
#[cfg(test)]
mod test_support;
mod thumbnails;
mod turning;
mod volume_values;

use std::fmt;
use std::path::PathBuf;

use fresnel_app::App;
use fresnel_assets::{ProjectSettings, VirtualPath};
use fresnel_jobs::JobSystem;
use fresnel_platform::WindowSettings;
use fresnel_render::Camera;

pub use crate::hints::{FieldHint, InspectorHints};
use crate::host::EditorHost;
pub use crate::play::MakeGame;
pub use crate::scene_view::GridSettings;
use crate::scene_view::SceneView;

/// The editor window's width at first, in logical pixels: room for the panels around the scene.
const WINDOW_WIDTH: u32 = 1600;
/// The editor window's height at first, in logical pixels.
const WINDOW_HEIGHT: u32 = 900;

/// How a game's editor opens.
pub struct EditorSettings {
    /// The window's title: the game's editor.
    pub title: String,
    /// Where the layout of the panels is kept between sessions: a file of the developer's machine, out of the
    /// game's content and repository (`target/` suits).
    pub layout_file: PathBuf,
    /// The scene of the content to open at first, if any.
    pub scene: Option<VirtualPath>,
    /// How the inspector shows fields, where their values are not enough: the engine's components' hints, to
    /// which a game adds its own.
    pub hints: InspectorHints,
    /// How Play makes the game: its app as the game's binary makes it, without its first scene, which Play spawns
    /// from the scene being edited. Without it, the editor cannot play.
    pub game: Option<MakeGame>,
    /// The grid things are placed on at first: the game's kit's sizes. The tool bar changes it.
    pub grid: GridSettings,
    /// The game's project settings file (`project.ron`, ADR 0036), which File › Project settings… edits (ADR 0071).
    /// Its directory is the game's root, which the sprites' models are found from, to edit their pack settings
    /// (ADR 0072). Without it, the editor cannot edit either.
    pub project_file: Option<PathBuf>,
}

impl fmt::Debug for EditorSettings {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EditorSettings")
            .field("title", &self.title)
            .field("layout_file", &self.layout_file)
            .field("scene", &self.scene)
            .field("hints", &self.hints)
            .field("game", &self.game.as_ref().map(|_| "MakeGame"))
            .field("grid", &self.grid)
            .field("project_file", &self.project_file)
            .finish()
    }
}

impl EditorSettings {
    /// An editor titled `title`, keeping its layout in `layout_file`, opening no scene.
    #[must_use]
    pub fn new(title: impl Into<String>, layout_file: impl Into<PathBuf>) -> Self {
        Self {
            title: title.into(),
            layout_file: layout_file.into(),
            scene: None,
            hints: InspectorHints::default(),
            game: None,
            grid: GridSettings::default(),
            project_file: None,
        }
    }
}

/// Opens the editor's window on `app`, run on `jobs`, as `settings` say, until it is closed; then saves the layout
/// of its panels.
///
/// The editor has the collision meshes of `app` load, for its overlays to draw
/// ([`fresnel_physics::add_collision_meshes`]).
///
/// `app` holds what the game gives it: its content ([`VirtualFileSystem`](fresnel_assets::VirtualFileSystem)), its
/// [`ProjectSettings`] (the scene view looks from its camera angle), its components in the
/// [`SceneRegistry`](fresnel_assets::SceneRegistry), and what its scenes leave to code
/// ([`ClearColor`](fresnel_render::ClearColor), [`Tonemapping`](fresnel_render::Tonemapping)...): the exposure and
/// the grading are the scenes' own, global volumes. Call it from the main thread, once per process.
///
/// # Errors
///
/// Those of the window ([`fresnel_platform::run_hosted`]).
///
/// # Panics
///
/// As [`fresnel_platform::run_hosted`].
pub fn run(
    app: &mut App,
    jobs: &JobSystem,
    settings: EditorSettings,
) -> Result<(), fresnel_platform::Error> {
    fresnel_physics::add_collision_meshes(app);
    let camera = app
        .world()
        .resource::<ProjectSettings>()
        .map_or_else(Camera::default, Camera::for_project);
    let mut host = EditorHost::new(
        settings.title.clone(),
        SceneView::new(camera, settings.grid),
        settings.hints,
        settings.game,
        settings.project_file,
    );
    layout::load_layout(host.context(), &settings.layout_file);
    if let Some(scene) = settings.scene {
        host.open_scene(app.world_mut(), scene);
    }
    let mut window = WindowSettings::new(settings.title);
    window.width = WINDOW_WIDTH;
    window.height = WINDOW_HEIGHT;
    let result = fresnel_platform::run_hosted(app, jobs, window, &mut host);
    // Closed while playing: `app` is the edited app again.
    host.stop(app);
    layout::save_layout(host.context(), &settings.layout_file);
    result
}
