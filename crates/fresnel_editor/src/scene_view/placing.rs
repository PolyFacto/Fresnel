//! Placing entities in the scene view: a prefab, a packed sprite, or entities copied or duplicated, as one group
//! (ADR 0069). The group follows the cursor over the grid's plane, drawn by the real renderer where it would stand
//! (`crate::preview`); R turns it a quarter turn, a click places it, and placing goes on for the next one, until
//! Escape or a right click. A prefab or a sprite dragged out of the content browser is placed where it is dropped,
//! once; dropped elsewhere, or Escape, places nothing.

use egui::{DragAndDrop, Key, PointerButton, Response, Ui};
use fresnel_core::math::{Vec2, Vec3};

use super::ViewPlace;
use super::grid::Grid;
use crate::group::Group;
use crate::panels::{Action, ContentDrag};
use crate::turning::QUARTERS;

/// A group being placed.
#[derive(Debug)]
pub(crate) struct Placement {
    pub(crate) group: Group,
    /// What is placed, as the tool bar names it: a prefab's path, the entities copied.
    pub(crate) name: String,
    /// Quarter turns counterclockwise seen from above.
    pub(crate) turn: u8,
    /// Where the group's origin stands, once the cursor was over the plane; nowhere while a dragged group is out of
    /// the view.
    pub(crate) at: Option<Vec3>,
    /// Whether it is dragged out of the content browser: placed once, where dropped.
    pub(crate) is_dragged: bool,
}

impl Placement {
    /// `group`, named `name`, not turned, standing nowhere until the cursor is over the plane.
    pub(crate) fn new(group: Group, name: String) -> Self {
        Self {
            group,
            name,
            turn: 0,
            at: None,
            is_dragged: false,
        }
    }

    /// `group`, named `name`, dragged out of the content browser.
    pub(crate) fn dragged(group: Group, name: String) -> Self {
        Self {
            is_dragged: true,
            ..Self::new(group, name)
        }
    }
}

/// Follows the developer placing `placement` in the view's `response`, at `place`, on `grid`'s plane: moves it
/// under the cursor, turns it, asks for it to be placed; outlines the cell it is placed in. Returns whether placing goes
/// on: a dragged placement goes on until placed, which stops it.
pub(super) fn show(
    ui: &Ui,
    response: &Response,
    placement: &mut Placement,
    (grid, place): (&Grid, ViewPlace<'_>),
    actions: &mut Vec<Action>,
) -> bool {
    let (view, rect, pixels_per_point) = place;
    // While something is dragged, the view is not hovered, but holds the pointer.
    let pointer = if placement.is_dragged {
        response
            .contains_pointer()
            .then(|| ui.input(|input| input.pointer.hover_pos()))
            .flatten()
    } else {
        response.hover_pos()
    };
    match pointer {
        Some(point) => {
            let pixel = Vec2::new(point.x - rect.min.x, point.y - rect.min.y) * pixels_per_point;
            if let Some(at) = grid.place_under(view, pixel) {
                placement.at = Some(at);
            }
        }
        None if placement.is_dragged => placement.at = None,
        None => {}
    }
    let is_typing = ui.ctx().egui_wants_keyboard_input();
    if !is_typing && ui.input(|input| input.key_pressed(Key::R)) {
        placement.turn = (placement.turn + 1) % QUARTERS;
    }
    if let Some(at) = placement.at {
        grid.paint_cell(
            &ui.painter_at(rect),
            place,
            at,
            ui.visuals().selection.bg_fill,
        );
        if !placement.is_dragged && response.clicked_by(PointerButton::Primary) {
            actions.push(Action::Place);
        }
    }
    if placement.is_dragged {
        let is_dropped = ui.input(|input| input.pointer.any_released());
        if is_dropped && placement.at.is_some() {
            actions.push(Action::Place);
            return true;
        }
        // Dropped elsewhere, or Escape: egui drops what is dragged.
        return !is_dropped && DragAndDrop::has_payload_of_type::<ContentDrag>(ui.ctx());
    }
    let is_stopped = response.clicked_by(PointerButton::Secondary)
        || (!is_typing && ui.input(|input| input.key_pressed(Key::Escape)));
    !is_stopped
}
