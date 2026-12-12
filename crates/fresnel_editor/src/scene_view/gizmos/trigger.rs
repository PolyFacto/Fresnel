//! A trigger zone's gizmo: its box, the faces facing the camera veiled and the edges behind it faint (a wire box
//! alone reads both ways in isometric), its footprint on the ground (the grid's plane), and a knob on each of its
//! faces, faint behind the box. Dragging a knob moves its face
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
/// A square's corners in turn, as the bits of their indices along its two axes.
const AROUND: [usize; 4] = [0b00, 0b01, 0b11, 0b10];
/// How opaque the faces facing the camera and the footprint on the ground are: a veil showing the box's volume.
const FILL_OPACITY: f32 = 0.12;
/// How opaque what lies behind the box is (its hidden edges and knobs) and the footprint's outline.
const HIDDEN_OPACITY: f32 = 0.35;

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

/// Lays out the box, its footprint and the face knobs of each `selected` trigger zone, in the view of `sight`, into
/// `marks`; a face looking at the camera has no knob.
pub(super) fn lay_out(selected: &[Selected], sight: &Sight<'_>, marks: &mut Vec<Mark>) {
    let forward = sight.forward();
    // The corner farthest from the camera, as the bits of its index: its edges are behind the box.
    let far = (0..AXES.len())
        .filter(|&axis| forward[axis] > 0.0)
        .fold(0, |bits, axis| bits | (1 << axis));
    let faint = |opacity| TRIGGER_COLOR.gamma_multiply(opacity);
    for entity in selected {
        let Some((center, size)) = zone(entity) else {
            continue;
        };
        let corner_at = |index: usize| {
            let side = |axis: usize| if index & (1 << axis) == 0 { -0.5 } else { 0.5 };
            center + size * Vec3::new(side(0), side(1), side(2))
        };
        let corner = |index| sight.to_screen(corner_at(index));
        let footprint: Vec<_> = AROUND
            .iter()
            .map(|&index| {
                sight.to_screen(corner_at(index).truncate().extend(sight.ground_height()))
            })
            .collect();
        marks.push(Mark::guide(faint(FILL_OPACITY)).fill(footprint.clone()));
        marks.push(Mark::guide(faint(HIDDEN_OPACITY)).loop_through(footprint));
        for axis in 0..AXES.len() {
            // The face facing the camera along this axis: the side away from the farthest corner.
            let near_side = !far & (1 << axis);
            let face = AROUND
                .iter()
                .map(|&around| corner(spread(around, axis) | near_side))
                .collect();
            marks.push(Mark::guide(faint(FILL_OPACITY)).fill(face));
        }
        let (mut front, mut back) = (
            Mark::guide(TRIGGER_COLOR),
            Mark::guide(faint(HIDDEN_OPACITY)),
        );
        for index in 0..CORNERS {
            for axis in 0..AXES.len() {
                let other = index | (1 << axis);
                if other == index {
                    continue;
                }
                if index == far || other == far {
                    back = back.segment(corner(index), corner(other));
                } else {
                    front = front.segment(corner(index), corner(other));
                }
            }
        }
        marks.push(back);
        marks.push(front);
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
                let is_behind = face.outwards().dot(forward) > 0.0;
                let color = if is_behind {
                    faint(HIDDEN_OPACITY)
                } else {
                    TRIGGER_COLOR
                };
                marks.push(Mark::handle(Handle::Face(face), color).knob(knob));
            }
        }
    }
}

/// The corner index whose bits along the two axes other than `axis` are those of `around`, an index of a square's
/// corners (bit 0 the first other axis, bit 1 the second), its bit along `axis` clear.
fn spread(around: usize, axis: usize) -> usize {
    let others = (0..AXES.len()).filter(|&other| other != axis);
    others
        .enumerate()
        .filter(|&(bit, _)| around & (1 << bit) != 0)
        .fold(0, |index, (_, other)| index | (1 << other))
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
        assert_eq!(
            spread(0b01, 0),
            0b010,
            "a square across X spreads over Y and Z"
        );
        assert_eq!(spread(0b11, 1), 0b101);
        let knobs = marks.iter().filter(|mark| mark.handle.is_some()).count();
        assert_eq!(knobs, 2 * 6, "six knobs each");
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
