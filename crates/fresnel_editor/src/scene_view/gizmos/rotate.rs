//! Turning the selection around the vertical through the gizmos' anchor: a ring on the ground, shown when a
//! selected entity can face another way (a piece with a `Turn`, a sprite with a heading, a spot or an area light, a
//! volume's box, a decal). Dragging it turns every selected entity by the angle the pointer swept around the anchor
//! (`crate::turning`): by quarter turns when a piece with a `Turn` is selected, as pieces only turn so; else freely,
//! by steps of angles while the grid snaps.

use std::f32::consts::{PI, TAU};

use fresnel_app::Turn;
use fresnel_assets::SceneComponent;
use fresnel_core::math::Vec3;
use fresnel_render::{AnimatedSprite, AreaLight, Decal, SpotLight};
use fresnel_volumes::Volume;

use super::marks::Mark;
use super::{AXIS_COLORS, Dragged, Gesture, Handle, Selected, Sight};
use crate::turning::{QUARTER_TURN_DEG, QUARTERS, Rotation, nearest_quarters, turn};
use crate::volume_values::BOX_HEADING;

/// The ring's radius on the screen, in points: around the arrows.
const RING_RADIUS: f32 = 80.0;
/// The components of an entity that can face another way, beside a volume's box.
const TURNING: [&str; 5] = [
    Turn::NAME,
    AnimatedSprite::NAME,
    SpotLight::NAME,
    AreaLight::NAME,
    Decal::NAME,
];
/// Where the world's vertical axis lies in the axes: the ring takes its color.
const VERTICAL: usize = 2;

/// Lays out the ring around `anchor`, if a `selected` entity can face another way, in the view of `sight`, into
/// `marks`.
pub(super) fn lay_out(
    selected: &[Selected],
    anchor: Option<Vec3>,
    sight: &Sight<'_>,
    marks: &mut Vec<Mark>,
) {
    let turns = selected.iter().any(|entity| {
        TURNING.iter().any(|&name| entity.has(name))
            || entity.number(Volume::NAME, &BOX_HEADING).is_some()
    });
    let points_per_meter = sight.points_per_meter();
    let Some(anchor) = anchor.filter(|_| turns && points_per_meter > 0.0) else {
        return;
    };
    let ring = sight.ground_circle(anchor, RING_RADIUS / points_per_meter);
    marks.push(Mark::handle(Handle::Rotate, AXIS_COLORS[VERTICAL]).loop_through(ring));
}

/// The selection turned as the `gesture` follows the ring, in the view of `sight`.
pub(super) fn drag(gesture: &Gesture<'_>, sight: &Sight<'_>) -> Option<Dragged> {
    let pivot = gesture.pivot?;
    let angle_under = |point| {
        let offset = (sight.ground_under(point, pivot.z)? - pivot).truncate();
        (offset.length_squared() > f32::EPSILON).then(|| offset.y.atan2(offset.x))
    };
    let swept = (angle_under(gesture.to)? - angle_under(gesture.from)? + PI).rem_euclid(TAU) - PI;
    let by_quarters = gesture.started.iter().any(|entity| entity.has(Turn::NAME));
    let (rotation, degrees) = if by_quarters {
        let quarters = nearest_quarters(swept);
        let whole = quarters.rem_euclid(i32::from(QUARTERS)) as u8;
        (
            Rotation::Quarters(whole),
            f64::from(quarters) * QUARTER_TURN_DEG,
        )
    } else {
        let degrees = sight.snap_angle(swept.to_degrees());
        (Rotation::Free(degrees.to_radians()), f64::from(degrees))
    };
    let after = gesture.changed(|entity| turn(&mut entity.components, pivot, rotation));
    Some(Dragged {
        after,
        label: format!("{degrees:+.0}°"),
    })
}

#[cfg(test)]
mod tests {
    use egui::Modifiers;
    use fresnel_assets::{Number, SceneValue};

    use super::super::sight::tests::{TOLERANCE, VIEW, grid, view};
    use super::super::tests::entity;

    use super::*;

    /// The gesture sweeping from `from_angle` to `to_angle`, in degrees counterclockwise from X, around `pivot`,
    /// a meter away from it.
    fn sweep<'a>(
        sight: &Sight<'_>,
        started: &'a [Selected],
        pivot: Vec3,
        (from_angle, to_angle): (f32, f32),
    ) -> Gesture<'a> {
        let around = |degrees: f32| {
            let (sin, cos) = degrees.to_radians().sin_cos();
            sight.to_screen(pivot + Vec3::new(cos, sin, 0.0))
        };
        Gesture {
            started,
            pivot: Some(pivot),
            modifiers: Modifiers::NONE,
            from: around(from_angle),
            to: around(to_angle),
        }
    }

    #[test]
    fn pieces_turn_by_quarters_around_the_anchor() {
        let (view, grid) = (view(), grid());
        let sight = Sight::new((&view, VIEW, 1.0), &grid, Vec3::ZERO);
        let turned = |quarters| vec![(Turn::NAME, SceneValue::Number(Number::U8(quarters)))];
        let started = [
            entity(4, Vec3::new(2.0, 2.0, 0.0), turned(0)),
            entity(5, Vec3::new(3.0, 2.0, 0.0), turned(3)),
        ];
        let pivot = Vec3::new(2.0, 2.0, 0.0);
        let dragged = drag(&sweep(&sight, &started, pivot, (170.0, 100.0)), &sight).expect("seen");
        assert_eq!(dragged.label, "-90°");
        let moved = dragged.after[1].position().expect("a position");
        assert!(
            moved.distance(Vec3::new(2.0, 1.0, 0.0)) < TOLERANCE,
            "{moved}"
        );
        assert_eq!(
            dragged.after[1].get(Turn::NAME),
            Some(&SceneValue::Number(Number::U8(2)))
        );
    }

    #[test]
    fn sprites_turn_freely_by_steps() {
        let (view, grid) = (view(), grid());
        let sight = Sight::new((&view, VIEW, 1.0), &grid, Vec3::ZERO);
        let started = [entity(1, Vec3::ZERO, vec![])];
        let dragged = drag(
            &sweep(&sight, &started, Vec3::ZERO, (-170.0, 165.0)),
            &sight,
        )
        .expect("seen");
        assert_eq!(dragged.label, "-30°", "the short way, past the half turn");
    }
}
