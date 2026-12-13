//! A point light's range: the sphere it lights, drawn as isometric shows it. Its equator, the circle around the
//! light at its height, carries a knob; the sphere's outline (a circle, the camera being orthographic) and the pool
//! of light where the sphere meets the ground (the grid's plane) are drawn faint. Dragging the equator sizes the
//! range; the other selected lights' ranges (spot and area lights' too) grow by as much.

use egui::Color32;
use fresnel_assets::{SceneComponent, ValueStep};
use fresnel_core::math::Vec3;
use fresnel_render::{AreaLight, PointLight, SpotLight};

use super::marks::Mark;
use super::sight::screen_circle;
use super::{Dragged, Gesture, Handle, Selected, Sight};
use crate::icons::LIGHT_COLOR;

/// How opaque the lights' guides are (a range's outline, a cone's): faint beside their handles.
pub(super) const GUIDE_OPACITY: f32 = 0.5;
/// How opaque the pool of light on the ground is: a veil over the scene.
pub(super) const POOL_OPACITY: f32 = 0.15;
/// Where a light's range lies in its saved form, in meters.
pub(super) const RANGE: [ValueStep; 1] = [ValueStep::Field("range_m")];
/// The lights that have a range.
const RANGED: [&str; 3] = [PointLight::NAME, SpotLight::NAME, AreaLight::NAME];

/// Lays out the range of each `selected` point light standing somewhere, in the view of `sight`, into `marks`.
pub(super) fn lay_out(selected: &[Selected], sight: &Sight<'_>, marks: &mut Vec<Mark>) {
    for entity in selected {
        if let (Some(range), Some(at)) =
            (entity.number(PointLight::NAME, &RANGE), entity.position())
        {
            lay_out_reach(at, range, LIGHT_COLOR, sight, marks);
            marks.push(
                Mark::handle(Handle::Range(entity.number), LIGHT_COLOR)
                    .loop_through(sight.ground_circle(at, range))
                    .knob(sight.to_screen(at + sight.across() * range)),
            );
        }
    }
}

/// Lays out the reach of a point light of `range` meters standing `at`, in `color`, in the view of `sight`, into
/// `marks`: its pool of light on the ground and its outline, faint, then its equator.
pub(in crate::scene_view) fn lay_out_reach(
    at: Vec3,
    range: f32,
    color: Color32,
    sight: &Sight<'_>,
    marks: &mut Vec<Mark>,
) {
    let height = at.z - sight.ground_height();
    if height.abs() < range {
        let ground = at.truncate().extend(sight.ground_height());
        let pool: Vec<_> = sight
            .ground_circle(ground, (range * range - height * height).sqrt())
            .collect();
        lay_out_pool(pool, color, marks);
    }
    let outline = screen_circle(sight.to_screen(at), range * sight.points_per_meter());
    marks.push(Mark::guide(color.gamma_multiply(GUIDE_OPACITY)).loop_through(outline));
    marks.push(Mark::guide(color).loop_through(sight.ground_circle(at, range)));
}

/// Lays out the pool of light of `outline`, in points, a convex shape, in `color`, into `marks`: veiled, its
/// outline faint.
pub(super) fn lay_out_pool(outline: Vec<egui::Pos2>, color: Color32, marks: &mut Vec<Mark>) {
    marks.push(Mark::guide(color.gamma_multiply(POOL_OPACITY)).fill(outline.clone()));
    marks.push(Mark::guide(color.gamma_multiply(GUIDE_OPACITY)).loop_through(outline));
}

/// The selected point lights with their ranges grown as the `gesture` sizes the range of the light of `number`
/// along its equator, in the view of `sight`: by steps of heights while the grid snaps.
pub(super) fn drag_range(number: u32, gesture: &Gesture<'_>, sight: &Sight<'_>) -> Option<Dragged> {
    let grabbed = gesture.grabbed(number)?;
    let range = grabbed.number(PointLight::NAME, &RANGE)?;
    let at = grabbed.position()?;
    let reach = |point| {
        let under = sight.ground_under(point, at.z)?;
        Some((under - at).truncate().length())
    };
    Some(resize_ranges(
        gesture,
        sight,
        range,
        reach(gesture.to)? - reach(gesture.from)?,
    ))
}

/// The selected lights with their ranges grown as the grabbed one's, of `range` meters, grows by `growth`: by steps
/// of heights while the grid snaps, never below the smallest size.
pub(super) fn resize_ranges(
    gesture: &Gesture<'_>,
    sight: &Sight<'_>,
    range: f32,
    growth: f32,
) -> Dragged {
    let sized = sight
        .grid
        .snap_length(range + growth)
        .max(super::SMALLEST_M);
    Dragged {
        after: gesture.grow(&RANGED, &RANGE, sized - range),
        label: format!("{sized:.2} m"),
    }
}

#[cfg(test)]
mod tests {
    use egui::Modifiers;

    use super::super::sight::tests::{VIEW, grid, view};
    use super::super::tests::{entity, fields};

    use super::*;

    #[test]
    fn dragging_a_range_s_equator_outwards_grows_every_light_s() {
        let (view, grid) = (view(), grid());
        let sight = Sight::new((&view, VIEW, 1.0), &grid, Vec3::ZERO);
        let light = |number, name, range_m| {
            let value = fields("SavedLight", vec![("range_m", range_m)]);
            entity(number, Vec3::new(1.0, 1.0, 1.0), vec![(name, value)])
        };
        let started = [
            light(21, PointLight::NAME, 2.5),
            light(22, SpotLight::NAME, 2.0),
        ];
        let equator = |reach: f32| sight.to_screen(Vec3::new(1.0, 1.0 + reach, 1.0));
        let gesture = Gesture {
            started: &started,
            pivot: None,
            modifiers: Modifiers::NONE,
            from: equator(2.5),
            to: equator(3.04),
        };
        let dragged = drag_range(21, &gesture, &sight).expect("a light");
        assert_eq!(dragged.label, "3.00 m");
        let range = dragged.after[1]
            .number(SpotLight::NAME, &RANGE)
            .expect("a range");
        assert!((range - 2.5).abs() < 1e-5, "{range}");
    }
}
