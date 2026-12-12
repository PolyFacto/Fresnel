//! The editor as the window's host: egui sees the window's events first, lays out the panels each frame, and the
//! renderer draws the scene into the scene view and the panels around it (ADR 0065).

use egui::{Context, ViewportId};
use egui_winit::State;
use fresnel_app::{App, FrameTime};
use fresnel_assets::VirtualPath;
use fresnel_core::{error, info};
use fresnel_ecs::World;
use fresnel_platform::{Host, HostFlow};
use fresnel_render::{Renderer, UiFrame};
use winit::event::WindowEvent;
use winit::window::Window;

use crate::document::Document;
use crate::paint::fill_frame;
use crate::panels::{self, Action, FrameRate, PanelState};
use crate::scene_view::SceneView;

/// The editor around the app: its interface, the scene it edits, and the scene view.
pub(crate) struct EditorHost {
    context: Context,
    /// The window's events as egui's input, once the window is open.
    input: Option<State>,
    /// Kept from frame to frame, for its memory.
    frame: UiFrame,
    document: Document,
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
    pub(crate) fn open_scene(&mut self, world: &mut World, path: VirtualPath) {
        self.document.open(world, path);
        self.scene_view.request_frame();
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
        let state = PanelState {
            world: app.world(),
            document: &self.document,
            debug_view: renderer.debug_view(),
            frame_rate: &self.frame_rate,
        };
        let (scene_view, actions) = (&mut self.scene_view, &mut self.actions);
        let mut output = self.context.run_ui(input.take_egui_input(window), |ui| {
            panels::show(ui, &state, scene_view, actions);
        });
        input.handle_platform_output(window, output.platform_output);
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
        renderer.render_ui(app.world(), self.scene_view.panel(), &self.frame)?;
        Ok(self.apply_actions(app, renderer))
    }
}
