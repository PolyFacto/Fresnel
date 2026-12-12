//! Placing entities in the scene view: a prefab, a packed sprite, or entities copied or duplicated, as one group
//! (ADR 0069). The group follows the cursor over the grid's plane, drawn by the real renderer where it would stand
//! (`crate::preview`); R turns it a quarter turn, a click places it, and placing goes on for the next one, until
//! Escape or a right click.

use egui::{Key, PointerButton, Response, Ui};
use fresnel_core::math::{Vec2, Vec3};

use super::ViewPlace;
use super::grid::Grid;
use crate::group::Group;
use crate::panels::Action;

/// Quarter turns in a whole turn.
const QUARTERS: u8 = 4;

/// A group being placed.
#[derive(Debug)]
pub(crate) struct Placement {
    pub(crate) group: Group,
    /// What is placed, as the tool bar names it: a prefab's path, the entities copied.
    pub(crate) name: String,
    /// Quarter turns counterclockwise seen from above.
    pub(crate) turn: u8,
    /// Where the group's origin stands, once the cursor was over the plane.
    pub(crate) at: Option<Vec3>,
}

impl Placement {
    /// `group`, named `name`, not turned, standing nowhere until the cursor is over the plane.
    pub(crate) fn new(group: Group, name: String) -> Self {
        Self {
            group,
            name,
            turn: 0,
            at: None,
        }
    }
}

/// Follows the developer placing `placement` in the view's `response`, at `place`, on `grid`'s plane: moves it
/// under the cursor, turns it, asks for it to be placed; paints the grid around it. Returns whether placing goes
/// on.
pub(super) fn show(
    ui: &Ui,
    response: &Response,
    placement: &mut Placement,
    (grid, place): (&Grid, ViewPlace<'_>),
    actions: &mut Vec<Action>,
) -> bool {
    let (view, rect, pixels_per_point) = place;
    if let Some(point) = response.hover_pos() {
        let pixel = Vec2::new(point.x - rect.min.x, point.y - rect.min.y) * pixels_per_point;
        if let Some(at) = grid.place_under(view, pixel) {
            placement.at = Some(at);
        }
    }
    let is_typing = ui.ctx().egui_wants_keyboard_input();
    if !is_typing && ui.input(|input| input.key_pressed(Key::R)) {
        placement.turn = (placement.turn + 1) % QUARTERS;
    }
    if let Some(at) = placement.at {
        grid.paint(
            &ui.painter_at(rect),
            place,
            (at, Some(at)),
            ui.visuals().selection.bg_fill,
        );
        if response.clicked_by(PointerButton::Primary) {
            actions.push(Action::Place);
        }
    }
    let is_stopped = response.clicked_by(PointerButton::Secondary)
        || (!is_typing && ui.input(|input| input.key_pressed(Key::Escape)));
    !is_stopped
}
