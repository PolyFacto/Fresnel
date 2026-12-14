//! A volume's gizmo (ADR 0080), beyond a box's faces (`boxes`): a cylinder, its top and bottom circles, its outline
//! between them, its veil and its footprint on the ground (the grid's plane), a knob on its equator for its radius
//! and one on each end for its height (Shift moving one end alone, as a box's face); a sphere, its outline veiled,
//! its equator and its footprint, a knob on its equator for its radius. Around every shape, its blend margin: the
//! shape grown by it, a fainter outline, with a knob of its own. The other selected volumes grow by as much; by steps
//! of heights while the grid snaps. A global volume has no handle.

use egui::{Color32, Pos2};
use fresnel_assets::SceneComponent;
use fresnel_core::math::Vec3;
use fresnel_volumes::{Volume, VolumeShape, heading_axes};

use super::boxes::{Boxed, FILL_OPACITY, HIDDEN_OPACITY, Look, lay_out_box};
use super::marks::{Mark, convex_hull};
use super::sight::screen_circle;
use super::{Dragged, Gesture, Handle, SMALLEST_M, Selected, SideSizing, Sight};
use crate::icons::VOLUME_COLOR;
use crate::volume_values::{HEIGHT, MARGIN, RADIUS, volume_of};

/// How opaque a volume's margin is: fainter than its shape.
const MARGIN_OPACITY: f32 = 0.45;

/// An end of the cylinder of an entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct End {
    /// The entity's number.
    number: u32,
    is_top: bool,
}

impl End {
    /// The way the end moves outwards.
    fn outwards(self) -> Vec3 {
        if self.is_top { Vec3::Z } else { Vec3::NEG_Z }
    }
}

/// The volume of `entity` and where it stands, read from its saved form, if it holds one and stands somewhere.
fn placed(entity: &Selected) -> Option<(Vec3, Volume)> {
    Some((entity.position()?, volume_of(entity.get(Volume::NAME)?)?))
}

/// Lays out each `selected` volume standing somewhere, in the view of `sight`, into `marks`: a cylinder's or a
/// sphere's shape and knobs, and every shape's margin and its knob. A box's shape and knobs are its faces'
/// (`boxes`).
pub(super) fn lay_out(selected: &[Selected], sight: &Sight<'_>, marks: &mut Vec<Mark>) {
    for entity in selected {
        let Some((center, volume)) = placed(entity) else {
            continue;
        };
        if !matches!(volume.shape, VolumeShape::Box { .. }) {
            lay_out_shape(
                center,
                volume.shape,
                (VOLUME_COLOR, Look::Solid),
                sight,
                marks,
            );
        }
        lay_out_margin(center, &volume, VOLUME_COLOR, sight, marks);
        let number = entity.number;
        let knob = |at: Vec3, handle| Mark::handle(handle, VOLUME_COLOR).knob(sight.to_screen(at));
        match volume.shape {
            VolumeShape::Cylinder { radius_m, height_m } => {
                marks.push(knob(
                    center + sight.across() * radius_m,
                    Handle::Radius(number),
                ));
                for is_top in [false, true] {
                    let end = End { number, is_top };
                    marks.push(knob(
                        center + end.outwards() * height_m / 2.0,
                        Handle::End(end),
                    ));
                }
            }
            VolumeShape::Sphere { radius_m } => {
                marks.push(knob(
                    center + sight.across() * radius_m,
                    Handle::Radius(number),
                ));
            }
            VolumeShape::Box { .. } | VolumeShape::Everywhere => {}
        }
        if let Some((at, _)) = margin_knob(center, &volume, sight) {
            marks.push(knob(at, Handle::Margin(number)));
        }
    }
}

/// Lays out `volume` standing at `center`, in `color`, in the view of `sight`, into `marks`: its shape, then its
/// margin fainter around it. What the volumes overlay draws.
pub(in crate::scene_view) fn lay_out_volume(
    center: Vec3,
    volume: &Volume,
    color: Color32,
    sight: &Sight<'_>,
    marks: &mut Vec<Mark>,
) {
    lay_out_shape(center, volume.shape, (color, Look::Solid), sight, marks);
    lay_out_margin(center, volume, color, sight, marks);
}

/// Lays out the margin of `volume` standing at `center`, if it has one: its shape grown by it, a fainter outline
/// (a box's corners a little beyond its margin's true, rounded outline, as the volumes' debug view draws them).
fn lay_out_margin(
    center: Vec3,
    volume: &Volume,
    color: Color32,
    sight: &Sight<'_>,
    marks: &mut Vec<Mark>,
) {
    if volume.margin_m <= 0.0 {
        return;
    }
    let outline = (color.gamma_multiply(MARGIN_OPACITY), Look::Outline);
    lay_out_shape(
        center,
        grown(volume.shape, volume.margin_m),
        outline,
        sight,
        marks,
    );
}

/// `shape` grown by `margin_m` on every side.
fn grown(shape: VolumeShape, margin_m: f32) -> VolumeShape {
    match shape {
        VolumeShape::Box { size_m, heading } => VolumeShape::Box {
            size_m: size_m + Vec3::splat(2.0 * margin_m),
            heading,
        },
        VolumeShape::Cylinder { radius_m, height_m } => VolumeShape::Cylinder {
            radius_m: radius_m + margin_m,
            height_m: height_m + 2.0 * margin_m,
        },
        VolumeShape::Sphere { radius_m } => VolumeShape::Sphere {
            radius_m: radius_m + margin_m,
        },
        VolumeShape::Everywhere => VolumeShape::Everywhere,
    }
}

/// Lays out `shape` standing at `center`, in `color`, as `look` says, in the view of `sight`, into `marks`.
fn lay_out_shape(
    center: Vec3,
    shape: VolumeShape,
    look: (Color32, Look),
    sight: &Sight<'_>,
    marks: &mut Vec<Mark>,
) {
    match shape {
        VolumeShape::Box { size_m, heading } => {
            lay_out_box(&Boxed::upright(center, size_m, heading), look, sight, marks);
        }
        VolumeShape::Cylinder { radius_m, height_m } => {
            lay_out_cylinder(center, (radius_m, height_m), look, sight, marks);
        }
        VolumeShape::Sphere { radius_m } => lay_out_sphere(center, radius_m, look, sight, marks),
        VolumeShape::Everywhere => {}
    }
}

/// Lays out the footprint on the ground of a round shape of `radius_m` standing at `center`, in `color`: veiled, its
/// outline faint.
fn lay_out_footprint(
    center: Vec3,
    radius_m: f32,
    color: Color32,
    sight: &Sight<'_>,
    marks: &mut Vec<Mark>,
) {
    let ground = center.truncate().extend(sight.ground_height());
    let footprint: Vec<Pos2> = sight.ground_circle(ground, radius_m).collect();
    marks.push(Mark::guide(color.gamma_multiply(FILL_OPACITY)).fill(footprint.clone()));
    marks.push(Mark::guide(color.gamma_multiply(HIDDEN_OPACITY)).loop_through(footprint));
}

/// Lays out a vertical cylinder of `radius_m` and `height_m` around `center`, as `look` says: solid, veiled, its
/// footprint on the ground, the half of its bottom circle behind it faint; as an outline, its edges alone.
fn lay_out_cylinder(
    center: Vec3,
    (radius_m, height_m): (f32, f32),
    (color, look): (Color32, Look),
    sight: &Sight<'_>,
    marks: &mut Vec<Mark>,
) {
    let half = Vec3::Z * height_m / 2.0;
    let (top, bottom) = (center + half, center - half);
    let top_circle: Vec<Pos2> = sight.ground_circle(top, radius_m).collect();
    let bottom_circle: Vec<Pos2> = sight.ground_circle(bottom, radius_m).collect();
    let side = sight.across() * radius_m;
    let mut edges = Mark::guide(color).loop_through(top_circle.iter().copied());
    for side in [side, -side] {
        edges = edges.segment(sight.to_screen(bottom + side), sight.to_screen(top + side));
    }
    if look == Look::Outline {
        marks.push(edges.loop_through(bottom_circle));
        return;
    }
    lay_out_footprint(center, radius_m, color, sight, marks);
    let outline = convex_hull(top_circle.iter().chain(&bottom_circle).copied().collect());
    marks.push(Mark::guide(color.gamma_multiply(FILL_OPACITY)).fill(outline));
    // The bottom circle's half towards the camera shows; the other lies behind the cylinder.
    let forward = sight.forward();
    let mut hidden = Mark::guide(color.gamma_multiply(HIDDEN_OPACITY));
    let next = bottom_circle.iter().cycle().skip(1);
    for ((&from, &to), index) in bottom_circle.iter().zip(next).zip(0..) {
        let angle = (index as f32 + 0.5) * std::f32::consts::TAU / bottom_circle.len() as f32;
        let (sin, cos) = angle.sin_cos();
        if Vec3::new(cos, sin, 0.0).dot(forward) > 0.0 {
            hidden = hidden.segment(from, to);
        } else {
            edges = edges.segment(from, to);
        }
    }
    marks.push(hidden);
    marks.push(edges);
}

/// Lays out a sphere of `radius_m` around `center`, as `look` says: solid, its outline veiled, its equator faint and
/// its footprint on the ground; as an outline, its outline alone.
fn lay_out_sphere(
    center: Vec3,
    radius_m: f32,
    (color, look): (Color32, Look),
    sight: &Sight<'_>,
    marks: &mut Vec<Mark>,
) {
    // The camera is orthographic: the sphere's outline is a circle on the screen.
    let outline: Vec<Pos2> =
        screen_circle(sight.to_screen(center), radius_m * sight.points_per_meter()).collect();
    if look == Look::Solid {
        lay_out_footprint(center, radius_m, color, sight, marks);
        marks.push(Mark::guide(color.gamma_multiply(FILL_OPACITY)).fill(outline.clone()));
        marks.push(
            Mark::guide(color.gamma_multiply(HIDDEN_OPACITY))
                .loop_through(sight.ground_circle(center, radius_m)),
        );
    }
    marks.push(Mark::guide(color).loop_through(outline));
}

/// Where the margin's knob of `volume` standing at `center` stands, and the way it moves outwards: on the margin's
/// outline at the volume's middle height, where no other knob stands, even with no margin. A box's, off one of its
/// vertical edges, the one towards the right of the view; a cylinder's or a sphere's, on the left of its equator
/// (its radius' knob on the right). `None` for a global volume.
fn margin_knob(center: Vec3, volume: &Volume, sight: &Sight<'_>) -> Option<(Vec3, Vec3)> {
    let across = sight.across();
    let (edge, outwards) = match volume.shape {
        VolumeShape::Box { size_m, heading } => {
            let [right, front] = heading_axes(heading);
            let side = |axis: Vec3| if axis.dot(across) >= 0.0 { 1.0 } else { -1.0 };
            let (along_right, along_front) = (side(right), side(front));
            let edge = center
                + right * along_right * size_m.x / 2.0
                + front * along_front * size_m.y / 2.0;
            let outwards = (right * along_right + front * along_front).normalize_or_zero();
            (edge, outwards)
        }
        VolumeShape::Cylinder { radius_m, .. } | VolumeShape::Sphere { radius_m } => {
            (center - across * radius_m, -across)
        }
        VolumeShape::Everywhere => return None,
    };
    Some((edge + outwards * volume.margin_m, outwards))
}

/// The selected volumes with their radius grown as the `gesture` drags the radius knob of the one of `number`, in
/// the view of `sight`.
pub(super) fn drag_radius(
    number: u32,
    gesture: &Gesture<'_>,
    sight: &Sight<'_>,
) -> Option<Dragged> {
    let grabbed = gesture.grabbed(number)?;
    let was = grabbed.number(Volume::NAME, &RADIUS)?;
    let knob = grabbed.position()? + sight.across() * was;
    let moved = sight.moved_along(knob, sight.across(), gesture.from, gesture.to)?;
    let sized = sight.grid.snap_length(was + moved).max(SMALLEST_M);
    Some(Dragged {
        after: gesture.grow(&[Volume::NAME], &RADIUS, sized - was),
        label: format!("radius {sized:.2} m"),
    })
}

/// The selected cylinders with their height grown as the `gesture` drags `end`, in the view of `sight`: both ends
/// move as much, or, with Shift, the dragged one alone.
pub(super) fn drag_end(end: End, gesture: &Gesture<'_>, sight: &Sight<'_>) -> Option<Dragged> {
    let grabbed = gesture.grabbed(end.number)?;
    let was = grabbed.number(Volume::NAME, &HEIGHT)?;
    let knob = grabbed.position()? + end.outwards() * was / 2.0;
    let sizing = SideSizing {
        component: Volume::NAME,
        path: &HEIGHT,
        was,
        moved: sight.moved_along(knob, end.outwards(), gesture.from, gesture.to)?,
    };
    let (after, sized) = gesture.size_by_side(&sizing, sight, |_| Some(end.outwards()));
    Some(Dragged {
        after,
        label: format!("height {sized:.2} m"),
    })
}

/// The selected volumes with their margin grown as the `gesture` drags the margin knob of the one of `number`, in
/// the view of `sight`: never below none.
pub(super) fn drag_margin(
    number: u32,
    gesture: &Gesture<'_>,
    sight: &Sight<'_>,
) -> Option<Dragged> {
    let (center, volume) = placed(gesture.grabbed(number)?)?;
    let (knob, outwards) = margin_knob(center, &volume, sight)?;
    let moved = sight.moved_along(knob, outwards, gesture.from, gesture.to)?;
    let was = volume.margin_m;
    let sized = sight.grid.snap_length(was + moved).max(0.0);
    let after = gesture.changed(|entity| {
        if let Some(margin) = entity.number(Volume::NAME, &MARGIN) {
            entity.set_number(Volume::NAME, &MARGIN, (margin + sized - was).max(0.0));
        }
    });
    Some(Dragged {
        after,
        label: format!("margin {sized:.2} m"),
    })
}

#[cfg(test)]
mod tests {
    use egui::Modifiers;
    use fresnel_assets::SceneValue;
    use fresnel_volumes::SavedVolume;

    use super::super::sight::tests::{TOLERANCE, VIEW, grid, view};
    use super::super::tests::entity;

    use super::*;

    /// An entity numbered `number` holding `volume`, standing at `at`.
    fn holding(number: u32, at: Vec3, volume: &Volume) -> Selected {
        let value = SceneValue::of(&SavedVolume::from(volume)).expect("captured");
        entity(number, at, vec![(Volume::NAME, value)])
    }

    fn pit(margin_m: f32) -> Volume {
        Volume {
            margin_m,
            ..Volume::new(VolumeShape::Cylinder {
                radius_m: 2.0,
                height_m: 3.0,
            })
        }
    }

    #[test]
    fn a_cylinder_has_a_radius_two_ends_and_a_margin_to_drag() {
        let (view, grid) = (view(), grid());
        let sight = Sight::new((&view, VIEW, 1.0), &grid, Vec3::ZERO);
        let started = [
            holding(1, Vec3::ZERO, &pit(1.0)),
            holding(
                2,
                Vec3::new(5.0, 0.0, 0.0),
                &Volume::new(VolumeShape::Everywhere),
            ),
        ];
        let mut marks = Vec::new();
        lay_out(&started, &sight, &mut marks);
        let knobs = marks.iter().filter(|mark| mark.handle.is_some()).count();
        assert_eq!(knobs, 4, "a global volume has none");

        let knob = sight.across() * 2.0;
        let gesture = Gesture {
            started: &started,
            pivot: None,
            modifiers: Modifiers::NONE,
            from: sight.to_screen(knob),
            to: sight.to_screen(knob + sight.across() * 0.5),
        };
        let dragged = drag_radius(1, &gesture, &sight).expect("the equator shows");
        assert_eq!(dragged.label, "radius 2.50 m");

        let top = Vec3::Z * 1.5;
        let higher = Gesture {
            from: sight.to_screen(top),
            to: sight.to_screen(top + Vec3::Z * 0.5),
            modifiers: Modifiers::SHIFT,
            ..gesture
        };
        let dragged = drag_end(
            End {
                number: 1,
                is_top: true,
            },
            &higher,
            &sight,
        )
        .expect("shows");
        assert_eq!(dragged.label, "height 3.50 m");
        let center = dragged.after[0].position().expect("placed");
        assert!(center.abs_diff_eq(Vec3::Z * 0.25, TOLERANCE), "{center}");

        let (at, outwards) = margin_knob(Vec3::ZERO, &pit(1.0), &sight).expect("a margin");
        assert!(at.abs_diff_eq(-sight.across() * 3.0, TOLERANCE), "{at}");
        let wider = Gesture {
            from: sight.to_screen(at),
            to: sight.to_screen(at + outwards * 0.5),
            modifiers: Modifiers::NONE,
            ..gesture
        };
        let dragged = drag_margin(1, &wider, &sight).expect("shows");
        assert_eq!(dragged.label, "margin 1.50 m");
        assert_eq!(dragged.after[0].number(Volume::NAME, &MARGIN), Some(1.5));
        assert_eq!(dragged.after[1].number(Volume::NAME, &MARGIN), Some(0.5));
    }

    #[test]
    fn a_box_s_margin_knob_stands_off_its_edge_towards_the_view_s_right() {
        let (view, grid) = (view(), grid());
        let sight = Sight::new((&view, VIEW, 1.0), &grid, Vec3::ZERO);
        let crypt = Volume::new(VolumeShape::Box {
            size_m: Vec3::new(2.0, 2.0, 2.0),
            heading: 0.0,
        });
        let (at, outwards) = margin_knob(Vec3::ZERO, &crypt, &sight).expect("a margin");
        assert!((outwards.length() - 1.0).abs() < TOLERANCE);
        assert!(outwards.dot(sight.across()) > 0.0, "{outwards}");
        assert!((at.x.abs() - 1.0).abs() < TOLERANCE && (at.y.abs() - 1.0).abs() < TOLERANCE);
        let mut marks = Vec::new();
        lay_out_volume(Vec3::ZERO, &crypt, VOLUME_COLOR, &sight, &mut marks);
        assert!(!marks.is_empty());
    }
}
