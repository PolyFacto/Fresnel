//! The scene view: the central panel, showing the scene through the editor's own camera, which the developer pans
//! (dragging with the middle button), zooms (the wheel, towards the cursor) and frames (F, or the View menu); and
//! where the developer selects what to edit (`scene_view/selecting.rs`). While playing, it shows the game through
//! the game's camera, framed in the accent color, and the game hears the pointer over it (ADR 0068).

mod selecting;

use egui::{Color32, Key, LayerId, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2};
use fresnel_app::Position;
use fresnel_core::math::{UVec2, Vec2, Vec3};
use fresnel_ecs::World;
use fresnel_platform::GameArea;
use fresnel_render::{Camera, PickArea, ScenePanel};

use crate::editor_camera::EditorCamera;
use crate::paint::SCENE_TEXTURE;
use crate::panels::PanelState;
use crate::scene_entities::SceneEntities;
use crate::selection::Selection;
use selecting::Selecting;

/// What the scene's image shows of its texture: all of it.
const WHOLE_TEXTURE: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
/// How far around an entity's position framing it shows, in meters along each axis: a tile of the kit and the
/// edges of its neighbours.
const ENTITY_FRAME_REACH_M: f32 = 1.0;
/// Width of the frame around the view while the game plays, in points.
const PLAYING_FRAME_WIDTH: f32 = 2.0;

/// What to frame in the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FrameRequest {
    /// Every entity of the open scene.
    Scene,
    /// The selected entities.
    Selection,
}

/// The scene view's camera, the panel it showed last, and the selecting going on in it.
#[derive(Debug)]
pub(crate) struct SceneView {
    camera: EditorCamera,
    /// The panel as this frame laid it out: what the renderer draws the scene into. `None` when it has no area.
    panel: Option<ScenePanel>,
    /// Where the panel last had an area, in the window's pixels: where the game shows while playing.
    area: Option<GameArea>,
    /// The layer of the interface the view is drawn in, once laid out: the game hears the pointer over it, where
    /// no other layer (a menu, a dialog) covers it.
    layer: Option<LayerId>,
    /// What to frame as soon as it has entities.
    frame_request: Option<FrameRequest>,
    selecting: Selecting,
}

impl SceneView {
    /// A view through `camera`, until the developer moves it.
    pub(crate) fn new(camera: Camera) -> Self {
        Self {
            camera: EditorCamera::new(camera),
            panel: None,
            area: None,
            layer: None,
            frame_request: None,
            selecting: Selecting::default(),
        }
    }

    /// Frames what `request` says, as soon as it has entities.
    pub(crate) fn request_frame(&mut self, request: FrameRequest) {
        self.frame_request = Some(request);
    }

    /// The panel the scene is drawn into this frame.
    pub(crate) fn panel(&self) -> Option<ScenePanel> {
        self.panel
    }

    /// Where the view last had an area, in the window's pixels.
    pub(crate) fn area(&self) -> Option<GameArea> {
        self.area
    }

    /// The layer of the interface the view is drawn in, once laid out.
    pub(crate) fn layer(&self) -> Option<LayerId> {
        self.layer
    }

    /// The area of the panel whose entities the renderer should send back this frame, once.
    pub(crate) fn take_pick(&mut self) -> Option<PickArea> {
        self.selecting.take_pick()
    }

    /// Changes `selection` with the entities of index `picked` the renderer sent back, which `entities` number.
    pub(crate) fn receive_pick(
        &mut self,
        picked: &[u32],
        entities: &SceneEntities,
        selection: &mut Selection,
    ) {
        self.selecting.receive(picked, entities, selection);
    }

    /// Shows the scene of `state` in the space `ui` has left, on whole pixels; moves the camera, frames and changes
    /// `selection` as the developer asks. While playing, shows the game through its camera, and nothing else.
    pub(crate) fn show(&mut self, ui: &mut Ui, state: &PanelState<'_>, selection: &mut Selection) {
        let pixels_per_point = ui.ctx().pixels_per_point();
        let available = ui.available_rect_before_wrap();
        let pixel_min = (to_vec2(available.min) * pixels_per_point).round();
        let pixel_max = (to_vec2(available.max) * pixels_per_point).round();
        let size = (pixel_max - pixel_min).max(Vec2::ZERO).as_uvec2();
        if size.cmpeq(UVec2::ZERO).any() {
            self.panel = None;
            return;
        }
        let rect = Rect::from_min_max(
            to_pos2(pixel_min / pixels_per_point),
            to_pos2(pixel_max / pixels_per_point),
        );
        self.area = Some(GameArea {
            min: pixel_min.as_uvec2(),
            size,
        });
        self.layer = Some(ui.layer_id());
        if state.is_playing() {
            self.show_game(ui, state.world, rect, size);
            return;
        }
        // The panels' edges around the view are grabbed from either side: the view leaves them their margin.
        let grab_margin = ui.style().interaction.resize_grab_radius_side;
        let response = ui.allocate_rect(rect.shrink(grab_margin), Sense::click_and_drag());
        ui.painter()
            .image(SCENE_TEXTURE, rect, WHOLE_TEXTURE, Color32::WHITE);
        // The viewport's pixels from its top-left corner.
        let to_pixels = |point: Pos2| (to_vec2(point) - to_vec2(rect.min)) * pixels_per_point;
        if response.dragged_by(PointerButton::Middle)
            && let Some(point) = response.interact_pointer_pos()
        {
            let to = to_pixels(point);
            let from =
                to - Vec2::new(response.drag_delta().x, response.drag_delta().y) * pixels_per_point;
            self.camera.pan(size, from, to);
        }
        if let Some(point) = response.hover_pos() {
            let scroll = ui.input(|input| input.smooth_scroll_delta.y);
            if scroll != 0.0 {
                self.camera.zoom(size, to_pixels(point), scroll);
            }
            if ui.input(|input| input.key_pressed(Key::F)) {
                self.frame_request = Some(if selection.is_empty() {
                    FrameRequest::Scene
                } else {
                    FrameRequest::Selection
                });
            }
        }
        if let Some(request) = self.frame_request {
            self.frame(request, size, state, selection);
        }
        let view = self.camera.camera().view(size);
        self.selecting.show(
            ui,
            &response,
            (state.world, state.entities),
            (&view, rect, pixels_per_point),
            selection,
        );
        self.panel = Some(ScenePanel {
            camera: self.camera.camera(),
            size,
        });
    }

    /// Shows the game of `world` in `rect`, of `size` pixels, through its camera, framed in the accent color.
    /// Frames asked for are dropped: the editor's camera does not show.
    fn show_game(&mut self, ui: &Ui, world: &World, rect: Rect, size: UVec2) {
        self.frame_request = None;
        let painter = ui.painter();
        painter.image(SCENE_TEXTURE, rect, WHOLE_TEXTURE, Color32::WHITE);
        painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(PLAYING_FRAME_WIDTH, ui.visuals().selection.bg_fill),
            StrokeKind::Inside,
        );
        self.panel = Some(ScenePanel {
            camera: world.resource::<Camera>().copied().unwrap_or_default(),
            size,
        });
    }

    /// Frames what `request` says of the open scene of `state`, a viewport of `size` pixels, once there are entities
    /// with a position to frame. A request for the selection, none of which has a position, is dropped.
    fn frame(
        &mut self,
        request: FrameRequest,
        size: UVec2,
        state: &PanelState<'_>,
        selection: &Selection,
    ) {
        if state.document.scene().is_none() {
            self.frame_request = None;
            return;
        }
        let positions: Vec<Vec3> = match request {
            FrameRequest::Scene => positions(state.world, state.entities.iter().map(|(_, e)| e)),
            FrameRequest::Selection => {
                let selected = selection
                    .numbers()
                    .filter_map(|number| state.entities.entity(number));
                let reach = Vec3::splat(ENTITY_FRAME_REACH_M);
                positions(state.world, selected)
                    .into_iter()
                    .flat_map(|position| [position - reach, position + reach])
                    .collect()
            }
        };
        if !positions.is_empty() {
            self.camera.frame(size, positions);
            self.frame_request = None;
        } else if request == FrameRequest::Selection {
            self.frame_request = None;
        }
    }
}

/// The positions of those of `entities` of `world` that have one.
fn positions(world: &World, entities: impl Iterator<Item = fresnel_ecs::Entity>) -> Vec<Vec3> {
    entities
        .filter_map(|entity| world.get::<Position>(entity))
        .map(|position| position.current)
        .collect()
}

fn to_vec2(point: Pos2) -> Vec2 {
    Vec2::new(point.x, point.y)
}

fn to_pos2(point: Vec2) -> Pos2 {
    pos2(point.x, point.y)
}
