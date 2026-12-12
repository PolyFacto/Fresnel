//! The lights' gizmos.
//!
//! - A point light's range: the sphere it lights, drawn as isometric shows it. Its equator, the circle around the
//!   light at its height, carries a knob; the sphere's outline (a circle, the camera being orthographic) and the
//!   pool of light where the sphere meets the ground (the grid's plane) are drawn faint. Dragging the equator sizes
//!   the range; the other selected lights' ranges grow by as much.
//! - The sun (a directional light): a dome over the ground, the sun's knob where it stands in the sky, a line from
//!   it down to the dome's center (the way its light goes) and down to its foot on the ground. Dragging the knob
//!   moves the foot across the ground: its direction from the center is the sun's heading, and the nearer the
//!   center, the higher the sun. A sun standing nowhere has its dome at the view's center.

use egui::Color32;
use fresnel_assets::{SceneComponent, ValueStep};
use fresnel_core::math::Vec3;
use fresnel_render::{DirectionalLight, PointLight};

use super::marks::Mark;
use super::sight::screen_circle;
use super::{Dragged, Gesture, Handle, Selected, Sight};
use crate::icons::LIGHT_COLOR;

/// How opaque the lights' guides are (a range's outline, the sun's dome): faint beside their handles.
const GUIDE_OPACITY: f32 = 0.5;
/// How opaque the pool of light on the ground is: a veil over the scene.
const POOL_OPACITY: f32 = 0.15;
/// The dome's radius on the screen, in points.
const DOME_RADIUS: f32 = 70.0;
/// Where a point light's range lies in its saved form, in meters.
const RANGE: [ValueStep; 1] = [ValueStep::Field("range_m")];
/// Where a directional light's heading and elevation lie in its saved form, in degrees.
const HEADING: [ValueStep; 1] = [ValueStep::Field("heading_deg")];
const ELEVATION: [ValueStep; 1] = [ValueStep::Field("elevation_deg")];
/// Degrees in a whole turn: headings stay within one.
const WHOLE_TURN_DEG: f32 = 360.0;
/// The highest the sun stands, in degrees: straight above.
const HIGHEST_DEG: f32 = 90.0;

/// Lays out the range of each `selected` point light standing somewhere and the dome of each sun, in the view of
/// `sight`, into `marks`.
pub(super) fn lay_out(selected: &[Selected], sight: &Sight<'_>, marks: &mut Vec<Mark>) {
    for entity in selected {
        if let (Some(range), Some(at)) =
            (entity.number(PointLight::NAME, &RANGE), entity.position())
        {
            lay_out_range(entity.number, at, range, sight, marks);
        }
        let (Some(dome), Some((heading, elevation))) =
            (Dome::of(entity, sight), sun_angles(entity))
        else {
            continue;
        };
        let (center, foot, sun) = (
            sight.to_screen(dome.center),
            sight.to_screen(dome.foot(heading, elevation)),
            sight.to_screen(dome.sun(heading, elevation)),
        );
        marks.push(
            Mark::guide(LIGHT_COLOR.gamma_multiply(GUIDE_OPACITY))
                .loop_through(sight.ground_circle(dome.center, dome.radius_m))
                .segment(sun, foot),
        );
        marks.push(
            Mark::handle(Handle::Sun(entity.number), LIGHT_COLOR)
                .segment(sun, center)
                .knob(sun),
        );
    }
}

/// Lays out the range of `range` meters of the point light of `number` standing `at`, in the view of `sight`,
/// into `marks`: its reach, then the handle of its equator and its knob.
fn lay_out_range(number: u32, at: Vec3, range: f32, sight: &Sight<'_>, marks: &mut Vec<Mark>) {
    lay_out_reach(at, range, LIGHT_COLOR, sight, marks);
    marks.push(
        Mark::handle(Handle::Range(number), LIGHT_COLOR)
            .loop_through(sight.ground_circle(at, range))
            .knob(sight.to_screen(at + sight.across() * range)),
    );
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
        marks.push(Mark::guide(color.gamma_multiply(POOL_OPACITY)).fill(pool.clone()));
        marks.push(Mark::guide(color.gamma_multiply(GUIDE_OPACITY)).loop_through(pool));
    }
    let outline = screen_circle(sight.to_screen(at), range * sight.points_per_meter());
    marks.push(Mark::guide(color.gamma_multiply(GUIDE_OPACITY)).loop_through(outline));
    marks.push(Mark::guide(color).loop_through(sight.ground_circle(at, range)));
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
    let grown = reach(gesture.to)? - reach(gesture.from)?;
    let sized = sight.grid.snap_length(range + grown).max(super::SMALLEST_M);
    Some(Dragged {
        after: gesture.grow(PointLight::NAME, &RANGE, sized - range),
        label: format!("{sized:.2} m"),
    })
}

/// The selected suns turned and raised as the `gesture` places the sun of `number`, in the view of `sight`: by
/// steps of angles while the grid snaps.
pub(super) fn drag_sun(number: u32, gesture: &Gesture<'_>, sight: &Sight<'_>) -> Option<Dragged> {
    let grabbed = gesture.grabbed(number)?;
    let dome = Dome::of(grabbed, sight)?;
    let (heading, elevation) = sun_angles(grabbed)?;
    let from = sight.ground_under(gesture.from, dome.center.z)?;
    let to = sight.ground_under(gesture.to, dome.center.z)?;
    let (placed_heading, placed_elevation) =
        dome.angles_over(dome.foot(heading, elevation) + (to - from), heading);
    let (turned, raised) = (
        sight.snap_angle(placed_heading) - heading,
        sight.snap_angle(placed_elevation) - elevation,
    );
    let after = gesture.changed(|entity| {
        if let Some((heading, elevation)) = sun_angles(entity) {
            let name = DirectionalLight::NAME;
            entity.set_number(
                name,
                &HEADING,
                (heading + turned).rem_euclid(WHOLE_TURN_DEG),
            );
            entity.set_number(
                name,
                &ELEVATION,
                (elevation + raised).clamp(0.0, HIGHEST_DEG),
            );
        }
    });
    let (heading, elevation) = (
        (heading + turned).rem_euclid(WHOLE_TURN_DEG),
        (elevation + raised).clamp(0.0, HIGHEST_DEG),
    );
    Some(Dragged {
        after,
        label: format!("heading {heading:.0}°, elevation {elevation:.0}°"),
    })
}

/// The heading and the elevation of the sun `entity` holds, in degrees.
fn sun_angles(entity: &Selected) -> Option<(f32, f32)> {
    Some((
        entity.number(DirectionalLight::NAME, &HEADING)?,
        entity.number(DirectionalLight::NAME, &ELEVATION)?,
    ))
}

/// The dome a sun stands on, in the world.
struct Dome {
    center: Vec3,
    radius_m: f32,
}

impl Dome {
    /// The dome of the sun of `entity`, if it holds one: around its position, or the view's center if it stands
    /// nowhere; of the same size on the screen whatever the zoom.
    fn of(entity: &Selected, sight: &Sight<'_>) -> Option<Self> {
        let points_per_meter = sight.points_per_meter();
        (entity.has(DirectionalLight::NAME) && points_per_meter > 0.0).then(|| Self {
            center: entity.position().unwrap_or(sight.target),
            radius_m: DOME_RADIUS / points_per_meter,
        })
    }

    /// The point of the ground under the sun at `heading` and `elevation`, in degrees: a compass heading, 0 towards
    /// +Y, 90 towards +X.
    fn foot(&self, heading: f32, elevation: f32) -> Vec3 {
        let (sin, cos) = heading.to_radians().sin_cos();
        self.center + Vec3::new(sin, cos, 0.0) * self.radius_m * elevation.to_radians().cos()
    }

    /// Where the sun at `heading` and `elevation`, in degrees, stands on the dome.
    fn sun(&self, heading: f32, elevation: f32) -> Vec3 {
        self.foot(heading, elevation) + Vec3::Z * self.radius_m * elevation.to_radians().sin()
    }

    /// The heading and elevation, in degrees, of the sun over `foot`: straight above the center keeps `heading`.
    fn angles_over(&self, foot: Vec3, heading: f32) -> (f32, f32) {
        let offset = (foot - self.center).truncate();
        let distance = offset.length();
        let heading = if distance > f32::EPSILON {
            offset
                .x
                .atan2(offset.y)
                .to_degrees()
                .rem_euclid(WHOLE_TURN_DEG)
        } else {
            heading
        };
        let elevation = (distance / self.radius_m).min(1.0).acos().to_degrees();
        (heading, elevation)
    }
}

#[cfg(test)]
mod tests {
    use egui::Modifiers;
    use fresnel_assets::{Number, SceneValue, Shape};

    use super::super::sight::tests::{VIEW, grid, view};
    use super::super::tests::entity;

    use super::*;

    fn fields(name: &'static str, fields: Vec<(&'static str, f32)>) -> SceneValue {
        SceneValue::Struct {
            name,
            shape: Shape::Fields(
                fields
                    .into_iter()
                    .map(|(field, value)| (field, SceneValue::Number(Number::F32(value))))
                    .collect(),
            ),
        }
    }

    #[test]
    fn dragging_a_range_s_equator_outwards_grows_every_light_s() {
        let (view, grid) = (view(), grid());
        let sight = Sight::new((&view, VIEW, 1.0), &grid, Vec3::ZERO);
        let light = |number, range_m| {
            let value = fields("SavedPointLight", vec![("range_m", range_m)]);
            entity(
                number,
                Vec3::new(1.0, 1.0, 1.0),
                vec![(PointLight::NAME, value)],
            )
        };
        let started = [light(21, 2.5), light(22, 2.0)];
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
            .number(PointLight::NAME, &RANGE)
            .expect("a range");
        assert!((range - 2.5).abs() < 1e-5, "{range}");
    }

    #[test]
    fn the_sun_rises_as_its_foot_nears_the_dome_s_center() {
        let (view, grid) = (view(), grid());
        let sight = Sight::new((&view, VIEW, 1.0), &grid, Vec3::new(4.0, 4.0, 0.0));
        let sun = fields(
            "SavedDirectionalLight",
            vec![("heading_deg", 90.0), ("elevation_deg", 0.0)],
        );
        let started = [Selected {
            number: 7,
            components: vec![(DirectionalLight::NAME, sun)],
        }];
        let dome = Dome::of(&started[0], &sight).expect("a sun");
        assert_eq!(dome.center, sight.target, "standing nowhere");
        let foot = dome.foot(90.0, 0.0);
        // Half way to the center, a little to the side: 60° high, turned towards +Y.
        let to = dome.center + Vec3::new(0.5 * dome.radius_m, 0.1 * dome.radius_m, 0.0);
        let gesture = Gesture {
            started: &started,
            pivot: None,
            modifiers: Modifiers::NONE,
            from: sight.to_screen(foot),
            to: sight.to_screen(to),
        };
        let dragged = drag_sun(7, &gesture, &sight).expect("a sun");
        assert_eq!(dragged.label, "heading 75°, elevation 60°");
    }
}
