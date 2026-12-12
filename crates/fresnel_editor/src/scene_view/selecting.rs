//! Selecting in the scene view: a click picks what the cursor shows (an icon, or the sprite at that pixel, through
//! its transparency), a drag with the left button picks what shows within a box, Escape selects nothing. Ctrl and
//! Shift toggle or add instead of replacing (see [`SelectMode`]).
//!
//! Sprites are picked by the renderer, from its id layer: the entities come back a few frames later, and change
//! the selection then.

use egui::{Color32, Key, PointerButton, Pos2, Rect, Response, Stroke, StrokeKind, Ui};
use fresnel_core::math::{UVec2, Vec2};
use fresnel_ecs::World;
use fresnel_render::PickArea;

use super::ViewPlace;
use crate::icons::{PlacedIcon, icon_at, icons_within, paint_icons, place_icons};
use crate::scene_entities::SceneEntities;
use crate::selection::{SelectMode, Selection};

/// The inside of the box being dragged: a faint white veil, premultiplied.
const BOX_FILL: Color32 = Color32::from_rgba_premultiplied(24, 24, 24, 24);
/// The edge of the box being dragged.
const BOX_STROKE: Stroke = Stroke {
    width: 1.0,
    color: Color32::from_rgba_premultiplied(200, 200, 200, 200),
};

/// The icons of the view, the box being dragged, and the picks asked for.
#[derive(Debug, Default)]
pub(super) struct Selecting {
    /// Kept from frame to frame: once it fits the scene, placing the icons allocates nothing.
    icons: Vec<PlacedIcon>,
    /// Where the box being dragged started, in points.
    box_start: Option<Pos2>,
    /// The area the renderer should pick this frame.
    pick: Option<PickArea>,
    /// The pick on its way back.
    waiting: Option<WaitingPick>,
}

/// What a pick on its way back does once it arrives.
#[derive(Debug)]
struct WaitingPick {
    mode: SelectMode,
    /// The entities whose icons the box held, picked with the sprites.
    icons: Vec<u32>,
}

impl Selecting {
    /// Places and paints the icons of the `entities` of `world` in the view at `place`; if `is_selecting`, changes
    /// `selection`, or asks for a pick, as the developer clicks or drags in the view's `response`.
    pub(super) fn show(
        &mut self,
        ui: &Ui,
        response: &Response,
        (world, entities): (&World, &SceneEntities),
        place: ViewPlace<'_>,
        selection: &mut Selection,
        is_selecting: bool,
    ) {
        let (_, rect, _) = place;
        place_icons(&mut self.icons, world, entities, place);
        paint_icons(&ui.painter_at(rect), &self.icons, selection);
        if !is_selecting {
            self.box_start = None;
            return;
        }
        let mode = SelectMode::of(ui.input(|input| input.modifiers));
        if response.clicked_by(PointerButton::Primary)
            && let Some(point) = response.interact_pointer_pos()
        {
            if let Some(number) = icon_at(&self.icons, point) {
                self.waiting = None;
                selection.apply_from_view(mode, &[number]);
            } else {
                let area = Rect::from_min_max(point, point);
                self.ask(pixel_area(area, place), mode, Vec::new());
            }
        }
        self.drag_box(ui, response, place, mode);
        let is_typing = ui.ctx().memory(|memory| memory.focused().is_some());
        if !is_typing && ui.input(|input| input.key_pressed(Key::Escape)) {
            self.waiting = None;
            selection.clear();
        }
    }

    /// Follows the box dragged with the left button in the view's `response`, at `place`: paints it, and asks for
    /// a pick of what it holds, which changes the selection as `mode` says, once it is let go.
    fn drag_box(&mut self, ui: &Ui, response: &Response, place: ViewPlace<'_>, mode: SelectMode) {
        if response.drag_started_by(PointerButton::Primary) {
            self.box_start = ui.input(|input| input.pointer.press_origin());
        }
        let (Some(start), Some(end)) = (self.box_start, response.interact_pointer_pos()) else {
            return;
        };
        let area = Rect::from_two_pos(start, end);
        if response.drag_stopped_by(PointerButton::Primary) {
            self.box_start = None;
            let icons = icons_within(&self.icons, area).collect();
            self.ask(pixel_area(area, place), mode, icons);
        } else {
            let painter = ui.painter_at(place.1);
            painter.rect_filled(area, 0.0, BOX_FILL);
            painter.rect_stroke(area, 0.0, BOX_STROKE, StrokeKind::Inside);
        }
    }

    /// Asks the renderer to pick `area`; the entities it sends back, with those of `icons`, change the selection as
    /// `mode` says. Replaces the pick on its way.
    fn ask(&mut self, area: PickArea, mode: SelectMode, icons: Vec<u32>) {
        self.pick = Some(area);
        self.waiting = Some(WaitingPick { mode, icons });
    }

    /// The area the renderer should pick this frame, once.
    pub(super) fn take_pick(&mut self) -> Option<PickArea> {
        self.pick.take()
    }

    /// Changes `selection` with the entities of index `picked` the renderer sent back, which `entities` number, and
    /// the icons the pick held, as the pick asked. Nothing happens if no pick is on its way (Escape forgot it).
    pub(super) fn receive(
        &mut self,
        picked: &[u32],
        entities: &SceneEntities,
        selection: &mut Selection,
    ) {
        let Some(waiting) = self.waiting.take() else {
            return;
        };
        let mut numbers: Vec<u32> = picked
            .iter()
            .filter_map(|&index| entities.number_of_index(index))
            .chain(waiting.icons)
            .collect();
        numbers.sort_unstable();
        numbers.dedup();
        selection.apply_from_view(waiting.mode, &numbers);
    }
}

/// The pixels of the view at `place` that `area`, in points, covers: at least the pixel holding its corner.
fn pixel_area(area: Rect, (_, rect, pixels_per_point): ViewPlace<'_>) -> PickArea {
    let to_pixels =
        |point: Pos2| Vec2::new(point.x - rect.min.x, point.y - rect.min.y) * pixels_per_point;
    let min = to_pixels(area.min).floor().max(Vec2::ZERO).as_uvec2();
    let max = to_pixels(area.max).ceil().max(Vec2::ZERO).as_uvec2();
    PickArea {
        min,
        max: max.max(min + UVec2::ONE),
    }
}

#[cfg(test)]
mod tests {
    use egui::pos2;
    use fresnel_render::{Camera, CameraView};

    use super::*;

    /// The view's rectangle, in points.
    const VIEW: Rect = Rect::from_min_max(pos2(100.0, 50.0), pos2(300.0, 150.0));
    /// Pixels per point: a screen at 150 %.
    const SCALE: f32 = 1.5;

    fn view() -> CameraView {
        Camera::default().view(UVec2::new(300, 150))
    }

    #[test]
    fn a_click_picks_the_pixel_under_it_and_a_box_every_pixel_it_touches() {
        let view = view();
        let click = Rect::from_min_max(pos2(110.2, 60.0), pos2(110.2, 60.0));
        assert_eq!(
            pixel_area(click, (&view, VIEW, SCALE)),
            PickArea::pixel(UVec2::new(15, 15))
        );
        let dragged = Rect::from_min_max(pos2(90.0, 60.0), pos2(110.2, 70.0));
        assert_eq!(
            pixel_area(dragged, (&view, VIEW, SCALE)),
            PickArea {
                min: UVec2::new(0, 15),
                max: UVec2::new(16, 30)
            }
        );
    }

    #[test]
    fn a_pick_coming_back_changes_the_selection_as_it_was_asked() {
        let mut world = World::new();
        let (lantern, torch) = (world.spawn(()), world.spawn(()));
        let entities = SceneEntities::from_numbered(vec![(6, lantern), (22, torch)]);
        let mut selection = Selection::default();
        selection.apply(SelectMode::Replace, [3]);
        let mut selecting = Selecting::default();
        let area = PickArea::pixel(UVec2::ZERO);
        selecting.ask(area, SelectMode::Add, vec![22]);
        assert_eq!(selecting.take_pick(), Some(area));
        assert_eq!(selecting.take_pick(), None, "asked once");
        let stranger = world.spawn(());
        selecting.receive(
            &[lantern.index(), stranger.index(), torch.index()],
            &entities,
            &mut selection,
        );
        assert_eq!(selection.numbers().collect::<Vec<_>>(), [3, 6, 22]);
        selecting.receive(&[], &entities, &mut selection);
        assert_eq!(selection.numbers().count(), 3, "no pick on its way");
    }
}
