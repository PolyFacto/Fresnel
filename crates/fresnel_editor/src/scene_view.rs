//! The scene view: the central panel, showing the scene through the editor's own camera, which the developer pans
//! (dragging with the middle button), zooms (the wheel, towards the cursor) and frames on the scene (F, or the View
//! menu).

use egui::{Color32, Key, PointerButton, Pos2, Rect, Sense, Ui, pos2};
use fresnel_app::Position;
use fresnel_core::math::{UVec2, Vec2};
use fresnel_ecs::World;
use fresnel_render::{Camera, ScenePanel};

use crate::document::Document;
use crate::editor_camera::EditorCamera;
use crate::paint::SCENE_TEXTURE;

/// What the scene's image shows of its texture: all of it.
const WHOLE_TEXTURE: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));

/// The scene view's camera and the panel it showed last.
#[derive(Debug)]
pub(crate) struct SceneView {
    camera: EditorCamera,
    /// The panel as this frame laid it out: what the renderer draws the scene into. `None` when it has no area.
    panel: Option<ScenePanel>,
    /// Whether to frame the scene as soon as it has entities.
    is_frame_requested: bool,
}

impl SceneView {
    /// A view through `camera`, until the developer moves it.
    pub(crate) fn new(camera: Camera) -> Self {
        Self {
            camera: EditorCamera::new(camera),
            panel: None,
            is_frame_requested: false,
        }
    }

    /// Frames the open scene, as soon as it has entities.
    pub(crate) fn request_frame(&mut self) {
        self.is_frame_requested = true;
    }

    /// The panel the scene is drawn into this frame.
    pub(crate) fn panel(&self) -> Option<ScenePanel> {
        self.panel
    }

    /// Shows the scene in the space `ui` has left, on whole pixels, and moves the camera as the developer asks;
    /// frames the scene of `document` in `world` if asked.
    pub(crate) fn show(&mut self, ui: &mut Ui, world: &World, document: &Document) {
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
                self.is_frame_requested = true;
            }
        }
        if self.is_frame_requested {
            self.frame_scene(size, world, document);
        }
        self.panel = Some(ScenePanel {
            camera: self.camera.camera(),
            size,
        });
    }

    /// Frames the positions of the open scene's entities in a viewport of `size` pixels, once there are some.
    fn frame_scene(&mut self, size: UVec2, world: &World, document: &Document) {
        let Some((scene, _)) = document.scene() else {
            self.is_frame_requested = false;
            return;
        };
        let Some(spawner) = world.resource::<fresnel_assets::SceneSpawner>() else {
            return;
        };
        let mut positions = spawner
            .numbered(scene)
            .filter_map(|(_, entity)| world.get::<Position>(entity))
            .map(|position| position.current)
            .peekable();
        if positions.peek().is_some() {
            self.camera.frame(size, positions);
            self.is_frame_requested = false;
        }
    }
}

fn to_vec2(point: Pos2) -> Vec2 {
    Vec2::new(point.x, point.y)
}

fn to_pos2(point: Vec2) -> Pos2 {
    pos2(point.x, point.y)
}
