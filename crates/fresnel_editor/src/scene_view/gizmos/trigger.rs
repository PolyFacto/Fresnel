//! A trigger zone's gizmo: the edges of its box, and a knob on each of its faces. Dragging a knob moves its face
//! and the opposite one as much the other way, so that the box keeps its center: the entity's position, which a
//! torch's light shares with its zone. The other selected zones grow by as much along the same axis; by steps of
//! heights while the grid snaps.

use fresnel_assets::{SceneComponent, ValueStep};
use fresnel_core::math::Vec3;
use fresnel_physics::Trigger;

use super::marks::Mark;
use super::{AXES, AXIS_NAMES, Dragged, Gesture, Handle, SMALLEST_M, Selected, Sight};
use crate::icons::TRIGGER_COLOR;
/// A box's corners, each a choice of side along X, Y and Z: the bits of its index.
const CORNERS: usize = 8;

/// A face of the trigger zone of an entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Face {
    /// The entity's number.
    number: u32,
    /// The index of the axis the face looks along: X, Y, Z.
    axis: usize,
    /// Whether it looks the axis' way, rather than back.
    is_positive: bool,
}

impl Face {
    /// The way the face looks, a unit vector of the world.
    fn outwards(self) -> Vec3 {
        if self.is_positive {
            AXES[self.axis]
        } else {
            -AXES[self.axis]
        }
    }
}

/// Where a trigger zone's size along the axis of index `axis` lies in its saved form.
fn size_along(axis: usize) -> [ValueStep; 2] {
    [ValueStep::Field("size_m"), ValueStep::Element(axis)]
}

/// The center and the size of the trigger zone of `entity`, if it holds one and stands somewhere.
fn zone(entity: &Selected) -> Option<(Vec3, Vec3)> {
    let size = |axis| entity.number(Trigger::NAME, &size_along(axis));
    Some((entity.position()?, Vec3::new(size(0)?, size(1)?, size(2)?)))
}

/// Lays out the box and the face knobs of each `selected` trigger zone, in the view of `sight`, into `marks`; a
/// face looking at the camera has no knob.
pub(super) fn lay_out(selected: &[Selected], sight: &Sight<'_>, marks: &mut Vec<Mark>) {
    for entity in selected {
        let Some((center, size)) = zone(entity) else {
            continue;
        };
        let corner = |index: usize| {
            let side = |bit: usize| if index & (1 << bit) == 0 { -0.5 } else { 0.5 };
            sight.to_screen(center + size * Vec3::new(side(0), side(1), side(2)))
        };
        let mut edges = Mark::guide(TRIGGER_COLOR);
        for index in 0..CORNERS {
            for bit in 0..AXES.len() {
                if index & (1 << bit) == 0 {
                    edges = edges.segment(corner(index), corner(index | (1 << bit)));
                }
            }
        }
        marks.push(edges);
        for axis in 0..AXES.len() {
            if sight.way(center, AXES[axis]).is_none() {
                continue;
            }
            for is_positive in [false, true] {
                let face = Face {
                    number: entity.number,
                    axis,
                    is_positive,
                };
                let knob = sight.to_screen(center + face.outwards() * size[axis] / 2.0);
                marks.push(Mark::handle(Handle::Face(face), TRIGGER_COLOR).knob(knob));
            }
        }
    }
}

/// The selected trigger zones grown as the `gesture` moves `face`, in the view of `sight`.
pub(super) fn drag(face: Face, gesture: &Gesture<'_>, sight: &Sight<'_>) -> Option<Dragged> {
    let (center, size) = zone(gesture.grabbed(face.number)?)?;
    let moved = sight.moved_along(center, face.outwards(), gesture.from, gesture.to)?;
    let was = size[face.axis];
    let sized = sight.grid.snap_length(was + 2.0 * moved).max(SMALLEST_M);
    Some(Dragged {
        after: gesture.grow(Trigger::NAME, &size_along(face.axis), sized - was),
        label: format!("{} {sized:.2} m", AXIS_NAMES[face.axis]),
    })
}

#[cfg(test)]
mod tests {
    use fresnel_assets::{SceneValue, Shape};

    use super::super::sight::tests::{VIEW, grid, view};
    use super::super::tests::{entity, vec3};
    use super::*;

    fn trigger(number: u32, size_m: Vec3) -> Selected {
        let value = SceneValue::Struct {
            name: "SavedTrigger",
            shape: Shape::Fields(vec![("size_m", vec3(size_m))]),
        };
        entity(
            number,
            Vec3::new(0.0, 5.0, 0.0),
            vec![(Trigger::NAME, value)],
        )
    }

    #[test]
    fn a_face_dragged_out_grows_the_box_both_ways_and_every_zone_with_it() {
        let (view, grid) = (view(), grid());
        let sight = Sight::new((&view, VIEW, 1.0), &grid, Vec3::ZERO);
        let started = [
            trigger(18, Vec3::new(0.5, 0.5, 0.4)),
            trigger(22, Vec3::new(1.6, 1.6, 1.4)),
        ];
        let mut marks = Vec::new();
        lay_out(&started, &sight, &mut marks);
        assert_eq!(marks.len(), 2 * (1 + 6), "a box and six knobs each");
        let face = Face {
            number: 18,
            axis: 0,
            is_positive: false,
        };
        let knob = Vec3::new(-0.25, 5.0, 0.0);
        let gesture = Gesture {
            started: &started,
            pivot: None,
            from: sight.to_screen(knob),
            to: sight.to_screen(knob - Vec3::new(0.26, 0.0, 0.0)),
        };
        let dragged = drag(face, &gesture, &sight).expect("X shows");
        assert_eq!(dragged.label, "x 1.00 m");
        let size = |selected: &Selected| selected.number(Trigger::NAME, &size_along(0));
        assert_eq!(size(&dragged.after[0]), Some(1.0));
        let other = size(&dragged.after[1]).expect("a size");
        assert!((other - 2.1).abs() < 1e-5, "{other}");
        assert_eq!(dragged.after[0].position(), Some(Vec3::new(0.0, 5.0, 0.0)));
    }
}
