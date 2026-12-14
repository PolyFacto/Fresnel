//! The boxes gizmos size, the same handles for each kind: a trigger zone's (along the world's axes), a volume's box
//! (turned about the vertical by its heading) and a decal's (along its image's width and height and its aim). Each
//! is drawn with its faces facing the camera veiled and the edges behind it faint (a wire box alone reads both ways
//! in isometric), its footprint on the ground (the grid's plane), and a knob on each of its faces, faint behind the
//! box.
//!
//! Dragging a knob moves its face and the opposite one as much the other way, so that the box keeps its center: a
//! zone's and a volume's are their entity's position, which a torch's light shares with its zone. With Shift held,
//! the dragged face alone moves: the entity's position moves half as far, its light with it. The other selected
//! boxes of the same kind grow by as much along the same axis; by steps of heights while the grid snaps. A decal's
//! sides scale its image, keeping its proportions; its ends, along its aim, set how deep it reaches.

use egui::Color32;
use fresnel_assets::{Handle, SceneComponent, ValueStep};
use fresnel_core::math::Vec3;
use fresnel_physics::Trigger;
use fresnel_render::{Decal, DecalBox};
use fresnel_volumes::{Volume, VolumeShape, heading_axes};

use super::dome::AIM_ELEVATION;
use super::marks::{Mark, convex_hull};
use super::{
    AXES, AXIS_NAMES, Dragged, Gesture, Handle as GizmoHandle, SMALLEST_M, Selected, Sight,
};
use crate::icons::{DECAL_COLOR, TRIGGER_COLOR, VOLUME_COLOR};
use crate::turning::AIM_HEADING;
use crate::volume_values::{box_size, volume_of};

/// A box's corners, each a choice of side along its three axes: the bits of its index.
const CORNERS: usize = 8;
/// A square's corners in turn, as the bits of their indices along its two axes.
const AROUND: [usize; 4] = [0b00, 0b01, 0b11, 0b10];
/// How opaque the faces facing the camera and the footprint on the ground are: a veil showing the box's volume.
pub(super) const FILL_OPACITY: f32 = 0.12;
/// How opaque what lies behind the box is (its hidden edges and knobs) and the footprint's outline.
pub(super) const HIDDEN_OPACITY: f32 = 0.35;
/// Where a decal's scale and depth lie in its saved form.
const DECAL_SCALE: [ValueStep; 1] = [ValueStep::Field("scale")];
const DECAL_DEPTH: [ValueStep; 1] = [ValueStep::Field("depth_m")];
/// The axis of a decal's box running along its aim: its depth. Its others run along its image.
const DECAL_DEPTH_AXIS: usize = 2;

/// A box in the world: its center, its own axes, and its size along them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::scene_view) struct Boxed {
    center: Vec3,
    /// Unit vectors at right angles to each other.
    axes: [Vec3; 3],
    /// In meters.
    size: Vec3,
}

impl Boxed {
    /// The box of `size` meters around `center`, standing upright, its own y axis pointing along `heading` (radians,
    /// a compass seen from above): a trigger zone's (heading 0) or a volume's.
    pub(in crate::scene_view) fn upright(center: Vec3, size: Vec3, heading: f32) -> Self {
        let [right, front] = heading_axes(heading);
        Self {
            center,
            axes: [right, front, Vec3::Z],
            size,
        }
    }

    /// The corner of `index`, its bits the sides along each axis.
    fn corner(&self, index: usize) -> Vec3 {
        (0..AXES.len()).fold(self.center, |corner, axis| {
            let side = if index & (1 << axis) == 0 { -0.5 } else { 0.5 };
            corner + self.axes[axis] * self.size[axis] * side
        })
    }

    /// The way a face of the box looks, along its axis of index `axis`, its way or back.
    fn outwards(&self, axis: usize, is_positive: bool) -> Vec3 {
        if is_positive {
            self.axes[axis]
        } else {
            -self.axes[axis]
        }
    }
}

impl From<DecalBox> for Boxed {
    fn from(placed: DecalBox) -> Self {
        let halves = [placed.half_width, placed.half_height, placed.half_depth];
        Self {
            center: placed.center,
            axes: halves.map(Vec3::normalize_or_zero),
            size: Vec3::from(halves.map(|half| 2.0 * half.length())),
        }
    }
}

/// How a box is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::scene_view) enum Look {
    /// Veiled faces, faint edges behind, its footprint on the ground.
    Solid,
    /// Its edges alone: a volume's margin around its shape.
    Outline,
}

/// What a box belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BoxKind {
    Trigger,
    Volume,
    Decal,
}

impl BoxKind {
    const ALL: [Self; 3] = [Self::Trigger, Self::Volume, Self::Decal];

    /// The component holding it: what the history knows its gestures by.
    pub(super) fn component(self) -> &'static str {
        match self {
            Self::Trigger => Trigger::NAME,
            Self::Volume => Volume::NAME,
            Self::Decal => Decal::NAME,
        }
    }

    fn color(self) -> Color32 {
        match self {
            Self::Trigger => TRIGGER_COLOR,
            Self::Volume => VOLUME_COLOR,
            Self::Decal => DECAL_COLOR,
        }
    }

    /// The box of this kind `entity` holds, if it holds one and stands somewhere.
    fn boxed(self, entity: &Selected) -> Option<Boxed> {
        let center = entity.position()?;
        match self {
            Self::Trigger => {
                let size = |axis| entity.number(Trigger::NAME, &trigger_size(axis));
                let size = Vec3::new(size(0)?, size(1)?, size(2)?);
                Some(Boxed::upright(center, size, 0.0))
            }
            Self::Volume => match volume_of(entity.get(Volume::NAME)?)?.shape {
                VolumeShape::Box { size_m, heading } => {
                    Some(Boxed::upright(center, size_m, heading))
                }
                _ => None,
            },
            Self::Decal => {
                let image = entity.decal_image?;
                Some(decal_of(entity)?.placed(center, image).into())
            }
        }
    }

    /// Gives the box of `entity`, `was`, the size `size` along its axis of index `axis`. A decal's scale keeps its
    /// box's center where it was.
    fn set_size(self, entity: &mut Selected, (axis, size): (usize, f32), was: &Boxed) {
        match self {
            Self::Trigger => entity.set_number(Trigger::NAME, &trigger_size(axis), size),
            Self::Volume => entity.set_number(Volume::NAME, &box_size(axis), size),
            Self::Decal => {
                if axis == DECAL_DEPTH_AXIS {
                    entity.set_number(Decal::NAME, &DECAL_DEPTH, size);
                    return;
                }
                let Some(scale) = entity.number(Decal::NAME, &DECAL_SCALE) else {
                    return;
                };
                entity.set_number(Decal::NAME, &DECAL_SCALE, scale * size / was.size[axis]);
                if let Some(now) = self.boxed(entity) {
                    entity.move_by(was.center - now.center);
                }
            }
        }
    }

    /// What a drag sizing the box of `entity` to `size` along `axis` shows.
    fn label(self, entity: &Selected, (axis, size): (usize, f32)) -> String {
        match self {
            Self::Trigger | Self::Volume => format!("{} {size:.2} m", AXIS_NAMES[axis]),
            Self::Decal if axis == DECAL_DEPTH_AXIS => format!("depth {size:.2} m"),
            Self::Decal => {
                let scale = entity.number(Decal::NAME, &DECAL_SCALE).unwrap_or_default();
                format!("scale {scale:.2}")
            }
        }
    }
}

/// Where a trigger zone's size along the axis of index `axis` lies in its saved form.
fn trigger_size(axis: usize) -> [ValueStep; 2] {
    [ValueStep::Field("size_m"), ValueStep::Element(axis)]
}

/// The decal of `entity`, read from its saved form, if it holds one: only its box matters here.
fn decal_of(entity: &Selected) -> Option<Decal> {
    let number = |path: &[ValueStep]| entity.number(Decal::NAME, path);
    // Its image is the selected entity's own, known apart: the handle is left at the first.
    let decal = Decal::new(Handle::from_index(0)).aimed(
        number(&AIM_HEADING)?.to_radians(),
        number(&AIM_ELEVATION)?.to_radians(),
    );
    Some(Decal {
        scale: number(&DECAL_SCALE)?,
        depth_m: number(&DECAL_DEPTH)?,
        ..decal
    })
}

/// A face of the box of an entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Face {
    /// The entity's number.
    number: u32,
    kind: BoxKind,
    /// The index of the box's axis the face looks along.
    axis: usize,
    /// Whether it looks the axis' way, rather than back.
    is_positive: bool,
}

impl Face {
    /// The component it sizes.
    pub(super) fn component(self) -> &'static str {
        self.kind.component()
    }
}

/// Lays out the box, its footprint and the face knobs of each box the `selected` entities hold, in the view of
/// `sight`, into `marks`; a face looking at the camera has no knob.
pub(super) fn lay_out(selected: &[Selected], sight: &Sight<'_>, marks: &mut Vec<Mark>) {
    let forward = sight.forward();
    for entity in selected {
        for kind in BoxKind::ALL {
            let Some(boxed) = kind.boxed(entity) else {
                continue;
            };
            let color = kind.color();
            lay_out_box(&boxed, (color, Look::Solid), sight, marks);
            for axis in 0..AXES.len() {
                if sight.way(boxed.center, boxed.axes[axis]).is_none() {
                    continue;
                }
                for is_positive in [false, true] {
                    let face = Face {
                        number: entity.number,
                        kind,
                        axis,
                        is_positive,
                    };
                    let outwards = boxed.outwards(axis, is_positive);
                    let knob = sight.to_screen(boxed.center + outwards * boxed.size[axis] / 2.0);
                    let is_behind = outwards.dot(forward) > 0.0;
                    let color = if is_behind {
                        color.gamma_multiply(HIDDEN_OPACITY)
                    } else {
                        color
                    };
                    marks.push(Mark::handle(GizmoHandle::Face(face), color).knob(knob));
                }
            }
        }
    }
}

/// Lays out `boxed` in `color`, as `look` says, in the view of `sight`, into `marks`: solid, its faces facing the
/// camera veiled, its edges behind it faint, and its footprint on the ground; as an outline, its edges alone.
pub(in crate::scene_view) fn lay_out_box(
    boxed: &Boxed,
    (color, look): (Color32, Look),
    sight: &Sight<'_>,
    marks: &mut Vec<Mark>,
) {
    let forward = sight.forward();
    // The corner farthest from the camera, as the bits of its index: its edges are behind the box.
    let far = (0..AXES.len())
        .filter(|&axis| boxed.axes[axis].dot(forward) > 0.0)
        .fold(0, |bits, axis| bits | (1 << axis));
    let faint = |opacity| color.gamma_multiply(opacity);
    let corner = |index| sight.to_screen(boxed.corner(index));
    if look == Look::Solid {
        let ground = sight.ground_height();
        let footprint = convex_hull(
            (0..CORNERS)
                .map(|index| sight.to_screen(boxed.corner(index).truncate().extend(ground)))
                .collect(),
        );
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
    }
    let back_color = match look {
        Look::Solid => faint(HIDDEN_OPACITY),
        Look::Outline => color,
    };
    let (mut front, mut back) = (Mark::guide(color), Mark::guide(back_color));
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

/// The selected boxes of `face`'s kind grown as the `gesture` moves `face`, in the view of `sight`.
pub(super) fn drag(face: Face, gesture: &Gesture<'_>, sight: &Sight<'_>) -> Option<Dragged> {
    let Face {
        kind,
        axis,
        is_positive,
        ..
    } = face;
    let grabbed = gesture.grabbed(face.number)?;
    let boxed = kind.boxed(grabbed)?;
    let outwards = boxed.outwards(axis, is_positive);
    let was = boxed.size[axis];
    let knob = boxed.center + outwards * was / 2.0;
    let moved = sight.moved_along(knob, outwards, gesture.from, gesture.to)?;
    let is_one_face = gesture.modifiers.shift;
    // Both faces move as much, or the dragged one alone.
    let faces_moved = if is_one_face { 1.0 } else { 2.0 };
    let sized = sight
        .grid
        .snap_length(was + faces_moved * moved)
        .max(SMALLEST_M);
    let after = gesture.changed(|entity| {
        let Some(boxed) = kind.boxed(entity) else {
            return;
        };
        let size = boxed.size[axis];
        let grown = (size + sized - was).max(SMALLEST_M);
        kind.set_size(entity, (axis, grown), &boxed);
        if is_one_face {
            // The opposite face stays: the center moves half as far as the face.
            entity.move_by(boxed.outwards(axis, is_positive) * (grown - size) / 2.0);
        }
    });
    let label = after
        .iter()
        .find(|entity| entity.number == face.number)
        .map(|entity| kind.label(entity, (axis, sized)))?;
    Some(Dragged { after, label })
}

#[cfg(test)]
mod tests {
    use egui::Modifiers;
    use fresnel_assets::{SceneValue, Shape};
    use fresnel_core::math::Vec2;
    use fresnel_render::DecalImage;
    use fresnel_volumes::SavedVolume;

    use super::super::sight::tests::{TOLERANCE, VIEW, grid, view};
    use super::super::tests::{entity, fields, vec3};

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
            kind: BoxKind::Trigger,
            axis: 0,
            is_positive: false,
        };
        let knob = Vec3::new(-0.25, 5.0, 0.0);
        let gesture = Gesture {
            started: &started,
            pivot: None,
            modifiers: Modifiers::NONE,
            from: sight.to_screen(knob),
            to: sight.to_screen(knob - Vec3::new(0.26, 0.0, 0.0)),
        };
        let dragged = drag(face, &gesture, &sight).expect("X shows");
        assert_eq!(dragged.label, "x 1.00 m");
        let size = |selected: &Selected| selected.number(Trigger::NAME, &trigger_size(0));
        assert_eq!(size(&dragged.after[0]), Some(1.0));
        let other = size(&dragged.after[1]).expect("a size");
        assert!((other - 2.1).abs() < 1e-5, "{other}");
        assert_eq!(dragged.after[0].position(), Some(Vec3::new(0.0, 5.0, 0.0)));
    }

    #[test]
    fn a_face_dragged_with_shift_moves_alone_and_the_zone_s_center_follows() {
        let (view, grid) = (view(), grid());
        let sight = Sight::new((&view, VIEW, 1.0), &grid, Vec3::ZERO);
        let started = [trigger(20, Vec3::new(0.5, 0.5, 0.4))];
        let face = Face {
            number: 20,
            kind: BoxKind::Trigger,
            axis: 2,
            is_positive: true,
        };
        let top = Vec3::new(0.0, 5.0, 0.2);
        let gesture = Gesture {
            started: &started,
            pivot: None,
            from: sight.to_screen(top),
            to: sight.to_screen(top + Vec3::new(0.0, 0.0, 0.41)),
            modifiers: Modifiers::SHIFT,
        };
        let dragged = drag(face, &gesture, &sight).expect("Z shows");
        assert_eq!(dragged.label, "z 0.80 m");
        let size = dragged.after[0]
            .number(Trigger::NAME, &trigger_size(2))
            .expect("a size");
        assert!((size - 0.8).abs() < 1e-5, "{size}");
        let center = dragged.after[0].position().expect("a position");
        assert!(
            center.distance(Vec3::new(0.0, 5.0, 0.2)) < 1e-5,
            "the bottom stays at {}",
            center.z - size / 2.0
        );
    }

    #[test]
    fn a_turned_volume_s_face_grows_it_along_its_own_axis() {
        let (view, grid) = (view(), grid());
        let sight = Sight::new((&view, VIEW, 1.0), &grid, Vec3::ZERO);
        let crypt = Volume::new(VolumeShape::Box {
            size_m: Vec3::new(2.0, 4.0, 3.0),
            heading: 90_f32.to_radians(),
        });
        let value = SceneValue::of(&SavedVolume::from(&crypt)).expect("captured");
        let started = [entity(3, Vec3::ZERO, vec![(Volume::NAME, value)])];
        let boxed = BoxKind::Volume.boxed(&started[0]).expect("a box");
        // Heading towards +X: its own x axis runs towards -Y.
        assert!(
            boxed.axes[0].abs_diff_eq(Vec3::NEG_Y, TOLERANCE),
            "{boxed:?}"
        );
        let face = Face {
            number: 3,
            kind: BoxKind::Volume,
            axis: 0,
            is_positive: true,
        };
        let knob = Vec3::new(0.0, -1.0, 0.0);
        let gesture = Gesture {
            started: &started,
            pivot: None,
            modifiers: Modifiers::NONE,
            from: sight.to_screen(knob),
            to: sight.to_screen(knob + Vec3::NEG_Y * 0.5),
        };
        let dragged = drag(face, &gesture, &sight).expect("its x shows");
        assert_eq!(dragged.label, "x 3.00 m");
        assert_eq!(
            dragged.after[0].number(Volume::NAME, &box_size(0)),
            Some(3.0)
        );
    }

    #[test]
    fn a_decal_s_side_scales_its_image_and_its_end_sets_its_depth() {
        let (view, grid) = (view(), grid());
        let sight = Sight::new((&view, VIEW, 1.0), &grid, Vec3::ZERO);
        let value = fields(
            "SavedDecal",
            vec![
                ("aim_heading_deg", 0.0),
                ("aim_elevation_deg", -90.0),
                ("scale", 1.0),
                ("depth_m", 1.0),
            ],
        );
        let mut scorch = entity(4, Vec3::new(1.0, 1.0, 0.0), vec![(Decal::NAME, value)]);
        scorch.decal_image = Some(DecalImage {
            size_m: Vec2::new(2.0, 1.0),
            offset_m: Vec2::new(0.5, 0.0),
        });
        let started = [scorch];
        let boxed = BoxKind::Decal.boxed(&started[0]).expect("a box");
        assert_eq!(boxed.size, Vec3::new(2.0, 1.0, 1.0));
        assert!(
            boxed
                .center
                .abs_diff_eq(Vec3::new(1.5, 1.0, 0.0), TOLERANCE)
        );
        // Its image's right runs along +X: the side there, dragged half a meter out, widens it by a meter.
        let face = Face {
            number: 4,
            kind: BoxKind::Decal,
            axis: 0,
            is_positive: true,
        };
        let knob = Vec3::new(2.5, 1.0, 0.0);
        let gesture = Gesture {
            started: &started,
            pivot: None,
            modifiers: Modifiers::NONE,
            from: sight.to_screen(knob),
            to: sight.to_screen(knob + Vec3::X * 0.5),
        };
        let dragged = drag(face, &gesture, &sight).expect("its width shows");
        assert_eq!(dragged.label, "scale 1.50");
        let scaled = BoxKind::Decal.boxed(&dragged.after[0]).expect("a box");
        assert!(
            scaled.center.abs_diff_eq(boxed.center, TOLERANCE),
            "it keeps its center: {scaled:?}"
        );
        let end = Face {
            axis: DECAL_DEPTH_AXIS,
            is_positive: false,
            ..face
        };
        let top = Vec3::new(1.5, 1.0, 0.5);
        let deeper = Gesture {
            from: sight.to_screen(top),
            to: sight.to_screen(top + Vec3::Z * 0.25),
            ..gesture
        };
        let dragged = drag(end, &deeper, &sight).expect("its depth shows");
        assert_eq!(dragged.label, "depth 1.50 m");
    }
}
