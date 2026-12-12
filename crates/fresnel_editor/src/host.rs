//! The editor as the window's host: egui sees the window's events first, lays out the panels each frame, and the
//! renderer draws the scene into the scene view and the panels around it (ADR 0065).

use egui::{Context, FullOutput, RawInput, ViewportId};
use egui_winit::State;
use fresnel_app::{App, FrameTime};
use fresnel_assets::VirtualPath;
use fresnel_core::{error, info};
use fresnel_ecs::{Entity, World};
use fresnel_platform::{Host, HostFlow};
use fresnel_render::{DebugView, Renderer, SceneSelection, UiFrame};
use winit::event::WindowEvent;
use winit::window::Window;

use crate::document::Document;
use crate::paint::fill_frame;
use crate::panels::{self, Action, FrameRate, PanelChanges, PanelState};
use crate::scene_entities::SceneEntities;
use crate::scene_view::{FrameRequest, SceneView};
use crate::selection::Selection;

/// The editor around the app: its interface, the scene it edits, what is selected of it, and the scene view.
pub(crate) struct EditorHost {
    context: Context,
    /// The window's events as egui's input, once the window is open.
    input: Option<State>,
    /// Kept from frame to frame, for its memory.
    frame: UiFrame,
    document: Document,
    /// The open scene's entities, gathered each frame.
    entities: SceneEntities,
    selection: Selection,
    /// The selected entities the renderer outlines, kept from frame to frame.
    outlined: Vec<Entity>,
    scene_view: SceneView,
    frame_rate: FrameRate,
    /// What the developer asked for in the frame, kept for its memory.
    actions: Vec<Action>,
}

impl EditorHost {
    /// The editor, showing the scene through `scene_view`.
    pub(crate) fn new(scene_view: SceneView) -> Self {
        Self {
            context: Context::default(),
            input: None,
            frame: UiFrame::new(),
            document: Document::default(),
            entities: SceneEntities::default(),
            selection: Selection::default(),
            outlined: Vec::new(),
            scene_view,
            frame_rate: FrameRate::default(),
            actions: Vec::new(),
        }
    }

    /// The interface's state: what the layout of the panels is saved from.
    pub(crate) fn context(&self) -> &Context {
        &self.context
    }

    /// Opens the scene at `path` of the content of `world`, closing the one open, and frames it once it appears.
    /// Nothing is selected.
    pub(crate) fn open_scene(&mut self, world: &mut World, path: VirtualPath) {
        self.document.open(world, path);
        self.selection.clear();
        self.scene_view.request_frame(FrameRequest::Scene);
    }

    /// Lays out the frame's interface with egui's `input`; returns egui's output.
    fn lay_out(&mut self, world: &World, debug_view: DebugView, input: RawInput) -> FullOutput {
        let state = PanelState {
            world,
            document: &self.document,
            entities: &self.entities,
            debug_view,
            frame_rate: &self.frame_rate,
        };
        let (selection, scene_view, actions) =
            (&mut self.selection, &mut self.scene_view, &mut self.actions);
        self.context.run_ui(input, |ui| {
            let changes = PanelChanges {
                selection: &mut *selection,
                scene_view: &mut *scene_view,
                actions: &mut *actions,
            };
            panels::show(ui, &state, changes);
        })
    }

    /// Applies what the developer asked for in the frame; returns whether the editor keeps running.
    fn apply_actions(&mut self, app: &mut App, renderer: &mut Renderer) -> HostFlow {
        let mut flow = HostFlow::Continue;
        let actions = std::mem::take(&mut self.actions);
        for action in &actions {
            match action {
                Action::OpenScene(path) => self.open_scene(app.world_mut(), path.clone()),
                Action::SaveScene => match self.document.save(app.world()) {
                    Ok(Some(path)) => info!("scene saved to `{}`", path.display()),
                    Ok(None) => {}
                    Err(problem) => error!("scene not saved: {problem}"),
                },
                Action::ShowDebugView(view) => renderer.set_debug_view(*view),
                Action::Quit => flow = HostFlow::Exit,
            }
        }
        self.actions = actions;
        self.actions.clear();
        flow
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

    fn window_event(&mut self, window: &Window, event: &WindowEvent) -> bool {
        self.input
            .as_mut()
            .is_some_and(|input| input.on_window_event(window, event).consumed)
    }

    fn render(
        &mut self,
        window: &Window,
        app: &mut App,
        renderer: &mut Renderer,
    ) -> Result<HostFlow, fresnel_render::Error> {
        let Some(input) = &mut self.input else {
            return Ok(HostFlow::Continue);
        };
        if let Some(time) = app.world().resource::<FrameTime>() {
            self.frame_rate.record(time.frame_secs());
        }
        self.entities.gather(app.world(), &self.document);
        if let Some(picked) = renderer.take_picked() {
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
        let selection = SceneSelection {
            selected: outlined(&mut self.outlined, &self.selection, &self.entities),
            pick: self.scene_view.take_pick(),
        };
        renderer.render_ui(
            app.world(),
            self.scene_view.panel(),
            &selection,
            &self.frame,
        )?;
        Ok(self.apply_actions(app, renderer))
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
