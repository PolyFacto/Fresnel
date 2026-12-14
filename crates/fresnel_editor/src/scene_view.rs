//! The scene view: the central panel, showing the scene through the editor's own camera, which the developer pans
//! (dragging with the middle button), zooms (the wheel, towards the cursor) and frames (F, or the View menu); where
//! the developer selects what to edit (`scene_view/selecting.rs`), places prefabs and sprites dragged out of the
//! content browser, and copies, on the grid (`scene_view/placing.rs`, `scene_view/grid.rs`), and moves, turns and
//! sizes the selection with gizmos (`scene_view/gizmos.rs`). Overlays show what the scene holds beyond its picture:
//! its collision, its trigger zones, its volumes, its lights' reaches (`scene_view/overlays.rs`). The view's center
//! is where the volumes are weighed while editing: their mood shows as the view pans into them. While playing, it
//! shows the game through the game's camera, framed in the accent color, with the overlays, and the game hears the
//! pointer over it (ADR 0068).

mod gizmos;
mod grid;
mod overlays;
mod placing;
mod selecting;

use egui::{
    Color32, DragAndDrop, Key, LayerId, PointerButton, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, pos2,
};
use fresnel_app::Position;
use fresnel_assets::SceneSpawner;
use fresnel_core::math::{UVec2, Vec2, Vec3};
use fresnel_ecs::World;
use fresnel_platform::GameArea;
use fresnel_render::{Camera, CameraView, PickArea, SceneGrid, ScenePanel};

use crate::editor_camera::EditorCamera;
use crate::paint::SCENE_TEXTURE;
use crate::panels::{Action, ContentDrag, PanelState};
use crate::prefab_light::PrefabLighting;
use crate::scene_entities::SceneEntities;
use crate::selection::Selection;
use gizmos::{Gizmos, Sight};
pub(crate) use grid::Grid;
pub use grid::GridSettings;
pub(crate) use overlays::{Overlay, Overlays};
pub(crate) use placing::Placement;
use selecting::Selecting;

/// What the scene's image shows of its texture: all of it.
const WHOLE_TEXTURE: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
/// How far around an entity's position framing it shows, in meters along each axis: a tile of the kit and the
/// edges of its neighbours.
const ENTITY_FRAME_REACH_M: f32 = 1.0;
/// Width of the frame around the view while the game plays, in points.
const PLAYING_FRAME_WIDTH: f32 = 2.0;

/// Where the scene view is: its camera, its rectangle in points, and the pixels in a point.
type ViewPlace<'a> = (&'a CameraView, Rect, f32);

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
    grid: Grid,
    /// What is being placed, if anything.
    placement: Option<Placement>,
    /// Whether what is dragged out of the content browser was asked to be placed already: once per drag.
    is_drag_placed: bool,
    gizmos: Gizmos,
    overlays: Overlays,
    /// The light a prefab opened alone is shown under.
    prefab_lighting: PrefabLighting,
}

impl SceneView {
    /// A view through `camera`, until the developer moves it, its grid set up as `grid` says.
    pub(crate) fn new(camera: Camera, grid: GridSettings) -> Self {
        Self {
            camera: EditorCamera::new(camera),
            panel: None,
            area: None,
            layer: None,
            frame_request: None,
            selecting: Selecting::default(),
            grid: Grid::new(grid),
            placement: None,
            is_drag_placed: false,
            gizmos: Gizmos::default(),
            overlays: Overlays::default(),
            prefab_lighting: PrefabLighting::default(),
        }
    }

    /// Lends the editor camera to `world`, the scene edited, as its `Camera`: what the engine's presentation reads
    /// of the view. The volumes are weighed at its target, the view's center, the reference point while editing:
    /// panning into a crypt previews its mood (ADR 0080). Never saved: the camera is no scene component.
    pub(crate) fn lend_camera(&self, world: &mut World) {
        world.insert_resource(self.camera.camera());
    }

    /// The grid, as the developer sets it.
    pub(crate) fn grid_mut(&mut self) -> &mut Grid {
        &mut self.grid
    }

    /// The overlays, as the developer turns them on.
    pub(crate) fn overlays_mut(&mut self) -> &mut Overlays {
        &mut self.overlays
    }

    /// The light a prefab opened alone is shown under.
    pub(crate) fn prefab_lighting(&self) -> PrefabLighting {
        self.prefab_lighting
    }

    /// The light a prefab opened alone is shown under, as the developer chooses it.
    pub(crate) fn prefab_lighting_mut(&mut self) -> &mut PrefabLighting {
        &mut self.prefab_lighting
    }

    /// Starts placing `placement`, in place of what was placed.
    pub(crate) fn start_placing(&mut self, placement: Placement) {
        self.placement = Some(placement);
    }

    /// Stops placing.
    pub(crate) fn stop_placing(&mut self) {
        self.placement = None;
    }

    /// What is being placed, if anything.
    pub(crate) fn placement(&self) -> Option<&Placement> {
        self.placement.as_ref()
    }

    /// Where a new entity goes: the point of the grid's plane at the center of the view as last laid out, snapped as
    /// places are; where the camera looks, at the plane's height, while the view has no area or sees the plane
    /// edge-on.
    pub(crate) fn center_place(&self) -> Vec3 {
        let camera = self.camera.camera();
        self.panel
            .and_then(|panel| {
                let center = panel.size.as_vec2() / 2.0;
                self.grid.place_under(&camera.view(panel.size), center)
            })
            .unwrap_or_else(|| camera.target.truncate().extend(self.grid.plane_m))
    }

    /// Frames what `request` says, as soon as it has entities.
    pub(crate) fn request_frame(&mut self, request: FrameRequest) {
        self.frame_request = Some(request);
    }

    /// The grid the renderer draws on the scene while editing: shown, or something placed.
    pub(crate) fn grid_lines(&self) -> Option<SceneGrid> {
        (self.grid.is_shown || self.placement.is_some()).then(|| self.grid.lines())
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

    /// Shows the scene of `state` in the space `ui` has left, on whole pixels, with the overlays turned on; moves
    /// the camera, frames, changes `selection`, places, moves, turns and sizes as the developer asks, the edits added
    /// to `actions`. While playing, shows the game through its camera, with the overlays, and nothing else.
    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        state: &PanelState<'_>,
        selection: &mut Selection,
        actions: &mut Vec<Action>,
    ) {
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
            self.show_game(ui, (state, selection), (rect, pixels_per_point), size);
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
        let camera = self.camera.camera();
        let view = camera.view(size);
        let place = (&view, rect, pixels_per_point);
        self.follow_drag(ui, &response, actions);
        // Placing this frame, even if this frame stops it: the key or the click stopping it selects nothing.
        let is_placing = self.placement.is_some();
        let scene = (state.world, state.entities);
        let sight = Sight::new(place, &self.grid, camera.target);
        self.overlays.lay_out(scene, selection, &sight, !is_placing);
        self.overlays.paint(&ui.painter_at(rect));
        if let Some(placement) = &mut self.placement
            && !placing::show(ui, &response, placement, (&self.grid, place), actions)
        {
            self.placement = None;
        }
        let has_pointer = !is_placing
            && self
                .gizmos
                .update(ui, &response, scene, selection, &sight, actions);
        self.selecting.show(
            ui,
            &response,
            scene,
            place,
            selection,
            !is_placing && !has_pointer,
        );
        if !is_placing {
            self.gizmos.paint(&ui.painter_at(rect));
        }
        self.panel = Some(ScenePanel {
            camera: self.camera.camera(),
            size,
        });
    }

    /// Asks, once per drag, to place the prefab or the sprite dragged out of the content browser as soon as it enters
    /// the view's `response`.
    fn follow_drag(&mut self, ui: &Ui, response: &Response, actions: &mut Vec<Action>) {
        let placeable =
            DragAndDrop::payload::<ContentDrag>(ui.ctx()).and_then(|drag| drag.placeable.clone());
        let Some(path) = placeable else {
            self.is_drag_placed = false;
            return;
        };
        if response.contains_pointer() && !self.is_drag_placed {
            self.is_drag_placed = true;
            actions.push(Action::StartPlacing(path));
        }
    }

    /// Shows the game of `state` in `rect`, of `size` pixels, `pixels_per_point`, through its camera, with the
    /// overlays turned on, those of `selection` brighter, framed in the accent color. Frames asked for are dropped:
    /// the editor's camera does not show.
    fn show_game(
        &mut self,
        ui: &Ui,
        (state, selection): (&PanelState<'_>, &Selection),
        (rect, pixels_per_point): (Rect, f32),
        size: UVec2,
    ) {
        self.frame_request = None;
        let camera = state
            .world
            .resource::<Camera>()
            .copied()
            .unwrap_or_default();
        let painter = ui.painter();
        painter.image(SCENE_TEXTURE, rect, WHOLE_TEXTURE, Color32::WHITE);
        let view = camera.view(size);
        let sight = Sight::new((&view, rect, pixels_per_point), &self.grid, camera.target);
        self.overlays
            .lay_out((state.world, state.entities), selection, &sight, false);
        self.overlays.paint(&ui.painter_at(rect));
        painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(PLAYING_FRAME_WIDTH, ui.visuals().selection.bg_fill),
            StrokeKind::Inside,
        );
        self.panel = Some(ScenePanel { camera, size });
    }

    /// Frames what `request` says of the open scene of `state`, a viewport of `size` pixels, each entity with the
    /// tiles around it, once the scene is spawned; a prefab's whole is framed with its origin. A request for a scene,
    /// or a selection, none of whose entities has a position is dropped: the view stays where it is.
    fn frame(
        &mut self,
        request: FrameRequest,
        size: UVec2,
        state: &PanelState<'_>,
        selection: &Selection,
    ) {
        let Some((scene, _)) = state.document.scene() else {
            self.frame_request = None;
            return;
        };
        let is_spawned = state
            .world
            .resource::<SceneSpawner>()
            .and_then(|spawner| spawner.first_unused(scene))
            .is_some();
        if !is_spawned {
            return;
        }
        self.frame_request = None;
        let entities: Vec<_> = match request {
            FrameRequest::Scene => state.entities.iter().map(|(_, entity)| entity).collect(),
            FrameRequest::Selection => selection
                .numbers()
                .filter_map(|number| state.entities.entity(number))
                .collect(),
        };
        let reach = Vec3::splat(ENTITY_FRAME_REACH_M);
        // A prefab is framed with its origin, where it is placed from: an empty one shows it.
        let origin =
            (request == FrameRequest::Scene && state.document.is_prefab()).then_some(Vec3::ZERO);
        let points: Vec<Vec3> = positions(state.world, entities.into_iter())
            .into_iter()
            .chain(origin)
            .flat_map(|position| [position - reach, position + reach])
            .collect();
        self.camera.frame(size, points);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::group::Group;

    #[test]
    fn the_grid_shows_at_first_and_while_placing_even_when_hidden() {
        let settings = GridSettings::default();
        let mut view = SceneView::new(Camera::default(), settings);
        view.grid_mut().plane_m = 0.1;
        let lines = Some(SceneGrid {
            plane_m: 0.1,
            step_m: settings.step_m,
        });
        assert_eq!(view.grid_lines(), lines);
        view.grid_mut().is_shown = false;
        assert_eq!(view.grid_lines(), None);
        view.start_placing(Placement::new(
            Group::from_values(Vec::new()),
            "nothing".to_owned(),
        ));
        assert_eq!(view.grid_lines(), lines);
    }
}
