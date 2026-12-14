//! The gizmos turning a light by its heading and elevation, on a dome of the same size on the screen whatever the
//! zoom: a circle on the horizontal plane through its center, a knob on the dome, a line from the center to the
//! knob, and one from the knob to its foot on the circle. Dragging the knob moves the foot across the plane: its
//! direction from the center is the heading, and the nearer the center, the farther from the horizon. By steps of
//! angles while the grid snaps.
//!
//! - The sun (a directional light): the knob is the sun in the sky, over the ground; the line from it to the center
//!   is the way its light goes. A sun standing nowhere has its dome at the view's center.
//! - The aim of a spot or an area light, or of a decal: the knob is where it shines (where a decal projects its
//!   image), around it; the line from it to the knob, its axis. It stays in the half of the dome it was in when
//!   grabbed, under the horizon or above: dragging cannot flip a light shining down to shine up, which the
//!   inspector does. A light along the horizon turns downwards.

use fresnel_assets::{SceneComponent, ValueStep};
use fresnel_core::math::Vec3;
use fresnel_render::{AreaLight, Decal, DirectionalLight, SpotLight};

use super::marks::Mark;
use super::{Dragged, Gesture, Handle, Selected, Sight};
use crate::icons::LIGHT_COLOR;
use crate::turning::AIM_HEADING;

/// How opaque the dome's guides are: faint beside its handle.
const GUIDE_OPACITY: f32 = 0.5;
/// The dome's radius on the screen, in points.
const DOME_RADIUS: f32 = 70.0;
/// Degrees in a whole turn: headings stay within one.
const WHOLE_TURN_DEG: f32 = 360.0;
/// The farthest from the horizon a light turns, in degrees: straight up or straight down.
const VERTICAL_DEG: f32 = 90.0;
/// Where a directional light's heading and elevation lie in its saved form, in degrees.
const SUN_HEADING: [ValueStep; 1] = [ValueStep::Field("heading_deg")];
const SUN_ELEVATION: [ValueStep; 1] = [ValueStep::Field("elevation_deg")];
/// Where the elevation of a spot or an area light's aim lies in its saved form, in degrees.
pub(super) const AIM_ELEVATION: [ValueStep; 1] = [ValueStep::Field("aim_elevation_deg")];
/// What aims: spot and area lights, and decals, projected as a spot light shines.
const AIMING: [&str; 3] = [SpotLight::NAME, AreaLight::NAME, Decal::NAME];

/// What a dome turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Bearing {
    /// Where the sun stands.
    Sun,
    /// Where a spot light shines, or an area light's lit side faces.
    Aim,
}

impl Bearing {
    /// The components holding it.
    fn components(self) -> &'static [&'static str] {
        match self {
            Self::Sun => &[DirectionalLight::NAME],
            Self::Aim => &AIMING,
        }
    }

    /// The component the history knows its gestures by.
    pub(super) fn component(self) -> &'static str {
        self.components()[0]
    }

    /// Where its heading and elevation lie in its components' saved forms, in degrees.
    fn paths(self) -> (&'static [ValueStep], &'static [ValueStep]) {
        match self {
            Self::Sun => (&SUN_HEADING, &SUN_ELEVATION),
            Self::Aim => (&AIM_HEADING, &AIM_ELEVATION),
        }
    }

    /// The lowest elevation it takes, in degrees: the sun stays over the horizon.
    fn lowest_deg(self) -> f32 {
        match self {
            Self::Sun => 0.0,
            Self::Aim => -VERTICAL_DEG,
        }
    }

    /// The component of `entity` holding it, if any.
    fn held_by(self, entity: &Selected) -> Option<&'static str> {
        self.components()
            .iter()
            .copied()
            .find(|&name| entity.has(name))
    }

    /// The heading and the elevation of `entity`, in degrees, if it holds the bearing.
    fn angles(self, entity: &Selected) -> Option<(f32, f32)> {
        let name = self.held_by(entity)?;
        let (heading, elevation) = self.paths();
        Some((
            entity.number(name, heading)?,
            entity.number(name, elevation)?,
        ))
    }

    /// The dome of `entity`, if it holds the bearing: around its position; a sun standing nowhere, around the
    /// view's center.
    fn dome(self, entity: &Selected, sight: &Sight<'_>) -> Option<Dome> {
        self.held_by(entity)?;
        let center = match self {
            Self::Sun => entity.position().unwrap_or(sight.target),
            Self::Aim => entity.position()?,
        };
        Dome::new(center, sight)
    }
}

/// Lays out the dome of each `selected` entity holding `bearing`, in the view of `sight`, into `marks`.
pub(super) fn lay_out(
    bearing: Bearing,
    selected: &[Selected],
    sight: &Sight<'_>,
    marks: &mut Vec<Mark>,
) {
    for entity in selected {
        let (Some(dome), Some((heading, elevation))) =
            (bearing.dome(entity, sight), bearing.angles(entity))
        else {
            continue;
        };
        let (center, foot, knob) = (
            sight.to_screen(dome.center),
            sight.to_screen(dome.foot(heading, elevation)),
            sight.to_screen(dome.knob(heading, elevation)),
        );
        marks.push(
            Mark::guide(LIGHT_COLOR.gamma_multiply(GUIDE_OPACITY))
                .loop_through(sight.ground_circle(dome.center, dome.radius_m))
                .segment(knob, foot),
        );
        marks.push(
            Mark::handle(Handle::Bearing(bearing, entity.number), LIGHT_COLOR)
                .segment(knob, center)
                .knob(knob),
        );
    }
}

/// The selected entities holding `bearing` turned as the `gesture` moves the knob of the one of `number`, in the
/// view of `sight`: by steps of angles while the grid snaps; the others turned and raised by as much.
pub(super) fn drag(
    bearing: Bearing,
    number: u32,
    gesture: &Gesture<'_>,
    sight: &Sight<'_>,
) -> Option<Dragged> {
    let grabbed = gesture.grabbed(number)?;
    let dome = bearing.dome(grabbed, sight)?;
    let (heading, elevation) = bearing.angles(grabbed)?;
    let from = sight.ground_under(gesture.from, dome.center.z)?;
    let to = sight.ground_under(gesture.to, dome.center.z)?;
    let (placed_heading, off_horizon) =
        dome.angles_over(dome.foot(heading, elevation) + (to - from), heading);
    let placed_elevation = if elevation > 0.0 || bearing == Bearing::Sun {
        off_horizon
    } else {
        -off_horizon
    };
    let (turned, raised) = (
        sight.snap_angle(placed_heading) - heading,
        sight.snap_angle(placed_elevation) - elevation,
    );
    let turn = |heading: f32, elevation: f32| {
        (
            (heading + turned).rem_euclid(WHOLE_TURN_DEG),
            (elevation + raised).clamp(bearing.lowest_deg(), VERTICAL_DEG),
        )
    };
    let (heading_path, elevation_path) = bearing.paths();
    let after = gesture.changed(|entity| {
        let (Some(name), Some((heading, elevation))) =
            (bearing.held_by(entity), bearing.angles(entity))
        else {
            return;
        };
        let (heading, elevation) = turn(heading, elevation);
        entity.set_number(name, heading_path, heading);
        entity.set_number(name, elevation_path, elevation);
    });
    let (heading, elevation) = turn(heading, elevation);
    Some(Dragged {
        after,
        label: format!("heading {heading:.0}°, elevation {elevation:.0}°"),
    })
}

/// A dome around a light, in the world.
struct Dome {
    center: Vec3,
    radius_m: f32,
}

impl Dome {
    /// The dome around `center`, of the same size on the screen whatever the zoom. `None` while the view shows
    /// nothing.
    fn new(center: Vec3, sight: &Sight<'_>) -> Option<Self> {
        let points_per_meter = sight.points_per_meter();
        (points_per_meter > 0.0).then(|| Self {
            center,
            radius_m: DOME_RADIUS / points_per_meter,
        })
    }

    /// The point of the circle's plane under the knob at `heading` and `elevation`, in degrees: a compass heading,
    /// 0 towards +Y, 90 towards +X.
    fn foot(&self, heading: f32, elevation: f32) -> Vec3 {
        let (sin, cos) = heading.to_radians().sin_cos();
        self.center + Vec3::new(sin, cos, 0.0) * self.radius_m * elevation.to_radians().cos()
    }

    /// Where the knob at `heading` and `elevation`, in degrees, stands on the dome.
    fn knob(&self, heading: f32, elevation: f32) -> Vec3 {
        self.foot(heading, elevation) + Vec3::Z * self.radius_m * elevation.to_radians().sin()
    }

    /// The heading of the knob over `foot` and how far from the horizon it stands, in degrees: straight over the
    /// center keeps `heading`.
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
        let off_horizon = (distance / self.radius_m).min(1.0).acos().to_degrees();
        (heading, off_horizon)
    }
}

#[cfg(test)]
mod tests {
    use egui::Modifiers;

    use super::super::sight::tests::{VIEW, grid, view};
    use super::super::tests::{entity, fields};

    use super::*;

    /// The drag of the knob of the first of `started`, holding `bearing`, from where it stands to half way to its
    /// dome's center, a little to the side: 60° from the horizon, turned towards +Y.
    fn half_way(bearing: Bearing, started: &[Selected], sight: &Sight<'_>) -> Dragged {
        let dome = bearing.dome(&started[0], sight).expect("a dome");
        let (heading, elevation) = bearing.angles(&started[0]).expect("angles");
        let to = dome.center + Vec3::new(0.5 * dome.radius_m, 0.1 * dome.radius_m, 0.0);
        let gesture = Gesture {
            started,
            pivot: None,
            modifiers: Modifiers::NONE,
            from: sight.to_screen(dome.foot(heading, elevation)),
            to: sight.to_screen(to),
        };
        drag(bearing, started[0].number, &gesture, sight).expect("dragged")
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
            decal_image: None,
        }];
        let dome = Bearing::Sun.dome(&started[0], &sight).expect("a sun");
        assert_eq!(dome.center, sight.target, "standing nowhere");
        let dragged = half_way(Bearing::Sun, &started, &sight);
        assert_eq!(dragged.label, "heading 75°, elevation 60°");
    }

    #[test]
    fn a_light_aimed_down_stays_down_and_every_aim_turns_by_as_much() {
        let (view, grid) = (view(), grid());
        let sight = Sight::new((&view, VIEW, 1.0), &grid, Vec3::ZERO);
        let aimed = |number, name, heading, elevation| {
            let value = fields(
                "SavedLight",
                vec![
                    ("aim_heading_deg", heading),
                    ("aim_elevation_deg", elevation),
                ],
            );
            entity(number, Vec3::new(1.0, 2.0, 3.0), vec![(name, value)])
        };
        let started = [
            aimed(3, SpotLight::NAME, 90.0, 0.0),
            aimed(4, AreaLight::NAME, 350.0, -80.0),
        ];
        let dragged = half_way(Bearing::Aim, &started, &sight);
        assert_eq!(dragged.label, "heading 75°, elevation -60°");
        let other = Bearing::Aim.angles(&dragged.after[1]).expect("angles");
        assert_eq!(
            other,
            (335.0, -90.0),
            "turned and lowered as far as it goes"
        );
        assert!(Bearing::Aim.dome(&started[0], &sight).is_some());
        let nowhere = Selected {
            number: 5,
            components: started[0].components[1..].to_vec(),
            decal_image: None,
        };
        assert!(Bearing::Aim.dome(&nowhere, &sight).is_none(), "aims stand");
    }
}
