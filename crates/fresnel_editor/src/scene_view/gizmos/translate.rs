//! Moving the selection: an arrow along each axis of the world, drawn as the projection shows it, and a square on
//! the ground between the X and Y arrows. Dragging an arrow moves every selected entity along its axis; dragging
//! the square, across the ground under the pointer. While the grid snaps, by whole cells along the ground and steps
//! of heights upwards: pieces standing on cells' centers stay there, and a lantern keeps its torch over its post.

use egui::{Color32, Pos2};
use fresnel_app::Position;
use fresnel_assets::SceneComponent;
use fresnel_core::math::Vec3;

use super::marks::Mark;
use super::{AXES, AXIS_COLORS, Dragged, Gesture, Handle, Sight};
use crate::saved_values::{point_of, set_point};

/// An arrow's length on the screen, in points.
const ARROW_LENGTH: f32 = 64.0;
/// The length and the half width of an arrow's head, in points.
const HEAD_LENGTH: f32 = 12.0;
const HEAD_HALF_WIDTH: f32 = 5.0;
/// Where the ground square spans along the X and Y arrows, as shares of their length.
const GROUND_SPAN: [f32; 2] = [0.2, 0.45];
/// The ground square: a light grey, over the felt as over the night.
const GROUND_COLOR: Color32 = Color32::from_rgb(220, 220, 220);

/// How a translation handle moves the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Movement {
    /// Along the world's axis of this index: X, Y, Z.
    Along(usize),
    /// Across the ground.
    Ground,
}

/// Lays out the arrows and the ground square at `anchor`, in the view of `sight`, into `marks`; an axis pointing
/// at the camera has no arrow.
pub(super) fn lay_out(anchor: Option<Vec3>, sight: &Sight<'_>, marks: &mut Vec<Mark>) {
    let Some(anchor) = anchor else {
        return;
    };
    let base = sight.to_screen(anchor);
    for (axis, direction) in AXES.into_iter().enumerate() {
        let Some(way) = sight.way(anchor, direction) else {
            continue;
        };
        let tip = base + way * ARROW_LENGTH;
        let neck = tip - way * HEAD_LENGTH;
        let side = way.rot90() * HEAD_HALF_WIDTH;
        marks.push(
            Mark::handle(Handle::Move(Movement::Along(axis)), AXIS_COLORS[axis])
                .segment(base, neck)
                .fill(vec![tip, neck + side, neck - side]),
        );
    }
    let (Some(x), Some(y)) = (sight.way(anchor, Vec3::X), sight.way(anchor, Vec3::Y)) else {
        return;
    };
    let [near, far] = GROUND_SPAN.map(|share| share * ARROW_LENGTH);
    let corners: Vec<Pos2> = [(near, near), (far, near), (far, far), (near, far)]
        .into_iter()
        .map(|(along_x, along_y)| base + x * along_x + y * along_y)
        .collect();
    marks.push(Mark::handle(Handle::Move(Movement::Ground), GROUND_COLOR).fill(corners));
}

/// The selection moved as `movement` follows the `gesture`, in the view of `sight`.
pub(super) fn drag(
    movement: Movement,
    gesture: &Gesture<'_>,
    sight: &Sight<'_>,
) -> Option<Dragged> {
    let pivot = gesture.pivot?;
    let offset = match movement {
        Movement::Along(axis) => {
            AXES[axis] * sight.moved_along(pivot, AXES[axis], gesture.from, gesture.to)?
        }
        Movement::Ground => {
            let from = sight.ground_under(gesture.from, pivot.z)?;
            let to = sight.ground_under(gesture.to, pivot.z)?;
            (to - from).truncate().extend(0.0)
        }
    };
    let offset = sight.grid.snap_offset(offset);
    let after = gesture.changed(|entity| {
        if let Some((_, value)) = entity
            .components
            .iter_mut()
            .find(|(name, _)| *name == Position::NAME)
            && let Some(point) = point_of(value)
        {
            set_point(value, point + offset);
        }
    });
    let label = match movement {
        Movement::Along(axis) => format!("{:+.2} m", offset[axis]),
        Movement::Ground => format!("{:+.2} m, {:+.2} m", offset.x, offset.y),
    };
    Some(Dragged { after, label })
}

#[cfg(test)]
mod tests {
    use super::super::sight::tests::{TOLERANCE, VIEW, grid, view};
    use super::super::tests::entity;
    use super::*;

    #[test]
    fn an_arrow_moves_every_entity_by_whole_cells_and_the_square_across_the_ground() {
        let (view, mut grid) = (view(), grid());
        let started = [
            entity(20, Vec3::new(1.0, 2.0, 0.0), vec![]),
            entity(21, Vec3::new(1.0, 2.0, 0.5), vec![]),
        ];
        let pivot = Vec3::new(1.0, 2.0, 0.0);
        let moved = |sight: &Sight<'_>, movement, to: Vec3| {
            let gesture = Gesture {
                started: &started,
                pivot: Some(pivot),
                from: sight.to_screen(pivot),
                to: sight.to_screen(to),
            };
            drag(movement, &gesture, sight).expect("seen")
        };
        let sight = Sight::new((&view, VIEW, 1.0), &grid, Vec3::ZERO);
        let along_x = moved(&sight, Movement::Along(0), pivot + Vec3::new(1.3, 0.0, 0.0));
        assert_eq!(along_x.after[0].position(), Some(Vec3::new(2.0, 2.0, 0.0)));
        assert_eq!(along_x.after[1].position(), Some(Vec3::new(2.0, 2.0, 0.5)));
        assert_eq!(along_x.label, "+1.00 m");
        let up = moved(
            &sight,
            Movement::Along(2),
            pivot + Vec3::new(0.0, 0.0, 0.26),
        );
        let raised = up.after[0].position().expect("a position");
        assert!((raised.z - 0.3).abs() < TOLERANCE, "{raised}");
        grid.snaps = false;
        let sight = Sight::new((&view, VIEW, 1.0), &grid, Vec3::ZERO);
        let across = moved(&sight, Movement::Ground, pivot + Vec3::new(0.4, -0.7, 0.0));
        let landed = across.after[1].position().expect("a position");
        assert!(
            landed.distance(Vec3::new(1.4, 1.3, 0.5)) < TOLERANCE,
            "{landed}"
        );
    }
}
