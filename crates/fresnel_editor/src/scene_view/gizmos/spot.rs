//! A spot light's cone, cut at its range: its edge (the circle where the cone meets its range, and its outline from
//! the light), the circle where its blend starts, faint, its axis, faint, and the pool where it meets the ground
//! (the grid's plane), veiled. A knob on the edge opens or closes the cone, by steps of angles while the grid snaps;
//! a knob at its tip sizes its range along its axis, by steps of heights. The other selected spots open by as much,
//! and the other selected lights' ranges grow by as much. The dome aims it (`dome`).

use std::f32::consts::FRAC_PI_2;

use egui::{Color32, Pos2};
use fresnel_assets::{SceneComponent, ValueStep};
use fresnel_core::math::Vec3;
use fresnel_render::{Color, SpotLight};

use super::dome::AIM_ELEVATION;
use super::lights::{GUIDE_OPACITY, RANGE, lay_out_pool, resize_ranges};
use super::marks::Mark;
use super::sight::circle_angles;
use super::{Dragged, Gesture, Handle, Selected, Sight};
use crate::icons::LIGHT_COLOR;
use crate::turning::AIM_HEADING;

/// Where a spot light's cone and its blend lie in its saved form: its full angle, in degrees, and a share.
const CONE_ANGLE: [ValueStep; 1] = [ValueStep::Field("cone_angle_deg")];
const CONE_BLEND: [ValueStep; 1] = [ValueStep::Field("cone_blend")];
/// The widest a cone opens, its full angle in degrees: a half-space.
const WIDEST_DEG: f32 = 180.0;
/// How many halvings find the edge of a cone's pool along each of its directions: finer than a pixel at any zoom
/// a hole is edited at.
const POOL_HALVINGS: u32 = 16;
/// How far into the pool of a light's range on the ground, as a share of its radius, the search for its cone's
/// pool may start: within it, not on its edge.
const POOL_INWARD: f32 = 0.99;

/// A spot light's cone as the gizmos draw it, in the world.
#[derive(Clone, Copy, Debug)]
pub(in crate::scene_view) struct Cone {
    apex: Vec3,
    /// Its axis, a unit vector, and two unit vectors at right angles to it and to each other.
    axis: Vec3,
    across: (Vec3, Vec3),
    /// Half its full angle, in radians, from 0 to a right angle.
    half_angle: f32,
    /// Half the angle within which its blend has not started, in radians.
    blend_half_angle: f32,
    range_m: f32,
}

impl Cone {
    /// The cone of `light`, standing `at`.
    pub(in crate::scene_view) fn new(at: Vec3, light: &SpotLight) -> Self {
        let axis = light.aim();
        let half_angle = (0.5 * light.cone_angle).clamp(0.0, FRAC_PI_2);
        // Blender's edge: the light is whole within the cosine of the half angle plus the blend's share of what
        // remains to 1 (`SpotCone`).
        let cos_half_angle = half_angle.cos();
        let blend = light.cone_blend.clamp(0.0, 1.0);
        let blend_half_angle = (cos_half_angle + (1.0 - cos_half_angle) * blend)
            .min(1.0)
            .acos();
        Self {
            apex: at,
            axis,
            across: axis.any_orthonormal_pair(),
            half_angle,
            blend_half_angle,
            range_m: light.range_m,
        }
    }

    /// The point at its range along its axis.
    fn tip(&self) -> Vec3 {
        self.apex + self.axis * self.range_m
    }

    /// The point at its range along `side`, a unit vector at right angles to its axis, `half_angle` from it.
    fn rim_point(&self, half_angle: f32, side: Vec3) -> Vec3 {
        let (sin, cos) = half_angle.sin_cos();
        self.apex + (self.axis * cos + side * sin) * self.range_m
    }

    /// The circle at its range `half_angle` from its axis, as the screen shows it.
    fn rim<'a>(&self, half_angle: f32, sight: &'a Sight<'_>) -> impl Iterator<Item = Pos2> + 'a {
        let (sin, cos) = half_angle.sin_cos();
        let center = self.apex + self.axis * self.range_m * cos;
        sight.circle(center, self.across, self.range_m * sin)
    }

    /// Whether `point` is lit: within the cone and its range.
    fn contains(&self, point: Vec3) -> bool {
        let offset = point - self.apex;
        let distance = offset.length();
        distance <= self.range_m && offset.dot(self.axis) >= distance * self.half_angle.cos()
    }

    /// The outline of what it lights of the horizontal plane at `height`, if anything: a convex shape, as the
    /// cone is up to a half-space. Found from a point within, along each direction of a circle, by halvings.
    fn pool(&self, height: f32) -> Option<Vec<Vec3>> {
        let above = self.apex.z - height;
        if above.abs() >= self.range_m {
            return None;
        }
        // The pool of its range on the plane, and where the axis meets the plane.
        let under = self.apex.truncate().extend(height);
        let radius = (self.range_m * self.range_m - above * above).sqrt();
        let axis_hit = (self.axis.z.abs() > f32::EPSILON)
            .then(|| -above / self.axis.z)
            .filter(|&along| along > 0.0)
            .map(|along| self.apex + self.axis * along);
        let towards_axis = self.axis.truncate().normalize_or_zero().extend(0.0);
        let start = axis_hit
            .into_iter()
            .chain([under + towards_axis * radius * POOL_INWARD, under])
            .find(|&point| self.contains(point))?;
        let farthest = 2.0 * radius;
        Some(
            circle_angles()
                .map(|angle| {
                    let (sin, cos) = angle.sin_cos();
                    let direction = Vec3::new(cos, sin, 0.0);
                    let (mut lit, mut unlit) = (0.0, farthest);
                    for _ in 0..POOL_HALVINGS {
                        let middle = 0.5 * (lit + unlit);
                        if self.contains(start + direction * middle) {
                            lit = middle;
                        } else {
                            unlit = middle;
                        }
                    }
                    start + direction * lit
                })
                .collect(),
        )
    }

    /// The way across its axis its knob stands on its edge: at right angles to the way the camera looks too, so
    /// that the edge shows widest there.
    fn knob_side(&self, sight: &Sight<'_>) -> Vec3 {
        self.axis
            .cross(sight.forward())
            .normalize_or(sight.across())
    }
}

/// The spot light of `entity` and where it stands, read from its saved form, if it holds one and stands somewhere.
fn spot(entity: &Selected) -> Option<(Vec3, SpotLight)> {
    let number = |path: &[ValueStep]| entity.number(SpotLight::NAME, path);
    // Only its shape matters here: its color and intensity are left out.
    let light = SpotLight::new(Color::WHITE, 0.0, number(&RANGE)?)
        .with_cone(number(&CONE_ANGLE)?.to_radians(), number(&CONE_BLEND)?)
        .aimed(
            number(&AIM_HEADING)?.to_radians(),
            number(&AIM_ELEVATION)?.to_radians(),
        );
    Some((entity.position()?, light))
}

/// Lays out the cone and its knobs of each `selected` spot light standing somewhere, in the view of `sight`, into
/// `marks`.
pub(super) fn lay_out(selected: &[Selected], sight: &Sight<'_>, marks: &mut Vec<Mark>) {
    for entity in selected {
        let Some((at, light)) = spot(entity) else {
            continue;
        };
        let cone = Cone::new(at, &light);
        lay_out_cone(&cone, LIGHT_COLOR, sight, marks);
        marks.push(
            Mark::handle(Handle::Reach(entity.number), LIGHT_COLOR)
                .knob(sight.to_screen(cone.tip())),
        );
        let edge = cone.rim_point(cone.half_angle, cone.knob_side(sight));
        marks.push(
            Mark::handle(Handle::Cone(entity.number), LIGHT_COLOR).knob(sight.to_screen(edge)),
        );
    }
}

/// Lays out `cone`, in `color`, in the view of `sight`, into `marks`: its pool on the ground, its axis and the
/// circle where its blend starts, faint, then its edge.
pub(in crate::scene_view) fn lay_out_cone(
    cone: &Cone,
    color: Color32,
    sight: &Sight<'_>,
    marks: &mut Vec<Mark>,
) {
    if let Some(pool) = cone.pool(sight.ground_height()) {
        let outline = pool.into_iter().map(|point| sight.to_screen(point));
        lay_out_pool(outline.collect(), color, marks);
    }
    let apex = sight.to_screen(cone.apex);
    marks.push(
        Mark::guide(color.gamma_multiply(GUIDE_OPACITY))
            .segment(apex, sight.to_screen(cone.tip()))
            .loop_through(cone.rim(cone.blend_half_angle, sight)),
    );
    let rim: Vec<Pos2> = cone.rim(cone.half_angle, sight).collect();
    let mut edge = Mark::guide(color);
    if let Some([left, right]) = outline(apex, &rim) {
        edge = edge.segment(apex, left).segment(apex, right);
    }
    marks.push(edge.loop_through(rim));
}

/// The points of `rim`, a convex closed line on the screen, where the lines from `apex` touch it: the cone's
/// outline. `None` when `apex` lies within the rim, the cone seen along its axis.
fn outline(apex: Pos2, rim: &[Pos2]) -> Option<[Pos2; 2]> {
    let middle = rim
        .iter()
        .fold(Pos2::ZERO, |sum, point| sum + point.to_vec2())
        / rim.len() as f32;
    let towards = middle - apex;
    if towards.length_sq() <= f32::EPSILON {
        return None;
    }
    // Each point's angle from the line to the rim's middle, as seen from the apex.
    let angle = |point: &&Pos2| {
        let offset = **point - apex;
        let cross = towards.x * offset.y - towards.y * offset.x;
        cross.atan2(towards.dot(offset))
    };
    let first = rim.iter().min_by(|a, b| angle(a).total_cmp(&angle(b)))?;
    let last = rim.iter().max_by(|a, b| angle(a).total_cmp(&angle(b)))?;
    // Seen from within, the rim spans every way around.
    (angle(&last) - angle(&first) < std::f32::consts::PI).then_some([*first, *last])
}

/// The selected spot lights opened as the `gesture` drags the knob on the edge of the cone of `number`, in the
/// view of `sight`: by steps of angles while the grid snaps; the others by as much.
pub(super) fn drag_cone(number: u32, gesture: &Gesture<'_>, sight: &Sight<'_>) -> Option<Dragged> {
    let grabbed = gesture.grabbed(number)?;
    let (at, light) = spot(grabbed)?;
    let was = grabbed.number(SpotLight::NAME, &CONE_ANGLE)?;
    let cone = Cone::new(at, &light);
    if cone.range_m <= f32::EPSILON {
        return None;
    }
    // The knob goes round the apex along the edge's arc, at the range: its angle grows by the meters along it over
    // the range, the full angle by twice as much.
    let side = cone.knob_side(sight);
    let (sin, cos) = cone.half_angle.sin_cos();
    let along_arc = side * cos - cone.axis * sin;
    let knob = cone.rim_point(cone.half_angle, side);
    let moved = sight.moved_along(knob, along_arc, gesture.from, gesture.to)?;
    let opened = (2.0 * moved / cone.range_m).to_degrees();
    let sized = sight.snap_angle(was + opened).clamp(0.0, WIDEST_DEG);
    let after = gesture.changed(|entity| {
        if let Some(angle) = entity.number(SpotLight::NAME, &CONE_ANGLE) {
            let opened = (angle + sized - was).clamp(0.0, WIDEST_DEG);
            entity.set_number(SpotLight::NAME, &CONE_ANGLE, opened);
        }
    });
    Some(Dragged {
        after,
        label: format!("cone {sized:.0}°"),
    })
}

/// The selected lights with their ranges grown as the `gesture` drags the tip of the cone of `number` along its
/// axis, in the view of `sight`: by steps of heights while the grid snaps.
pub(super) fn drag_reach(number: u32, gesture: &Gesture<'_>, sight: &Sight<'_>) -> Option<Dragged> {
    let (at, light) = spot(gesture.grabbed(number)?)?;
    let cone = Cone::new(at, &light);
    let moved = sight.moved_along(cone.tip(), cone.axis, gesture.from, gesture.to)?;
    Some(resize_ranges(gesture, sight, cone.range_m, moved))
}

#[cfg(test)]
mod tests {
    use egui::{Modifiers, pos2};
    use fresnel_core::math::Vec2;

    use super::super::sight::tests::{TOLERANCE, VIEW, grid, view};
    use super::super::tests::{entity, fields};

    use super::*;

    /// A spot of `range_m`, its cone of `cone_angle_deg` blended by half, `at`, aimed `aim_elevation_deg` from the
    /// horizon towards +Y.
    fn spotlight(
        number: u32,
        at: Vec3,
        (range_m, cone_angle_deg, aim_elevation_deg): (f32, f32, f32),
    ) -> Selected {
        let value = fields(
            "SavedSpotLight",
            vec![
                ("range_m", range_m),
                ("cone_angle_deg", cone_angle_deg),
                ("cone_blend", 0.5),
                ("aim_heading_deg", 0.0),
                ("aim_elevation_deg", aim_elevation_deg),
            ],
        );
        entity(number, at, vec![(SpotLight::NAME, value)])
    }

    fn cone_of(selected: &Selected) -> Cone {
        let (at, light) = spot(selected).expect("a spot");
        Cone::new(at, &light)
    }

    #[test]
    fn a_spot_straight_down_lights_a_disc_under_it() {
        // 3 m up, a cone of 90° reaching 5 m: a disc of 3 m on the ground, within the range's 4 m.
        let cone = cone_of(&spotlight(1, Vec3::new(1.0, 2.0, 3.0), (5.0, 90.0, -90.0)));
        let pool = cone.pool(0.0).expect("it reaches the ground");
        for point in &pool {
            let radius = (point.truncate() - Vec2::new(1.0, 2.0)).length();
            assert!((radius - 3.0).abs() < TOLERANCE, "{radius}");
        }
        assert!(cone.blend_half_angle < cone.half_angle);
        assert!(cone.pool(-6.0).is_none(), "out of range");
    }

    #[test]
    fn a_spot_aimed_along_the_horizon_lights_the_ground_only_within_its_range() {
        // 1 m up, aimed towards +Y, a cone of 120°: its lower edge, 60° under the horizon, meets the ground 1/√3 m
        // ahead, and its range of 2 m stops it √3 m away.
        let cone = cone_of(&spotlight(1, Vec3::new(0.0, 0.0, 1.0), (2.0, 120.0, 0.0)));
        let pool = cone.pool(0.0).expect("it reaches the ground");
        let nearest = pool
            .iter()
            .map(|point| point.y)
            .fold(f32::INFINITY, f32::min);
        let farthest = pool.iter().map(|point| point.y).fold(0.0, f32::max);
        assert!((nearest - 1.0 / 3_f32.sqrt()).abs() < 1e-2, "{nearest}");
        assert!((farthest - 3_f32.sqrt()).abs() < 1e-2, "{farthest}");
        let aimed_up = cone_of(&spotlight(1, Vec3::new(0.0, 0.0, 1.0), (2.0, 60.0, 90.0)));
        assert!(aimed_up.pool(0.0).is_none());
    }

    #[test]
    fn the_outline_touches_the_rim_unless_seen_along_the_axis() {
        let rim = [
            pos2(10.0, -1.0),
            pos2(12.0, 0.0),
            pos2(10.0, 1.0),
            pos2(8.0, 0.0),
        ];
        assert_eq!(
            outline(pos2(0.0, 0.0), &rim),
            Some([pos2(10.0, -1.0), pos2(10.0, 1.0)])
        );
        assert_eq!(outline(pos2(10.0, 0.0), &rim), None);
        assert_eq!(outline(pos2(9.5, 0.2), &rim), None);
    }

    #[test]
    fn dragging_the_edge_opens_every_spot_and_the_tip_sizes_every_range() {
        let (view, grid) = (view(), grid());
        let sight = Sight::new((&view, VIEW, 1.0), &grid, Vec3::ZERO);
        let started = [
            spotlight(5, Vec3::new(0.0, 0.0, 4.0), (4.0, 60.0, -90.0)),
            spotlight(6, Vec3::new(3.0, 0.0, 4.0), (3.0, 170.0, -45.0)),
        ];
        let cone = cone_of(&started[0]);
        let side = cone.knob_side(&sight);
        let knob = cone.rim_point(cone.half_angle, side);
        // 0.5 m along the arc at 4 m: 7.2° more half angle, 14.3° more cone, 75° snapped.
        let (sin, cos) = cone.half_angle.sin_cos();
        let gesture = Gesture {
            started: &started,
            pivot: None,
            modifiers: Modifiers::NONE,
            from: sight.to_screen(knob),
            to: sight.to_screen(knob + (side * cos - cone.axis * sin) * 0.5),
        };
        let dragged = drag_cone(5, &gesture, &sight).expect("the edge shows");
        assert_eq!(dragged.label, "cone 75°");
        let widest = dragged.after[1].number(SpotLight::NAME, &CONE_ANGLE);
        assert_eq!(widest, Some(WIDEST_DEG), "opened as far as it goes");

        let tip = Gesture {
            from: sight.to_screen(cone.tip()),
            to: sight.to_screen(cone.tip() - Vec3::Z * 0.52),
            ..gesture
        };
        let dragged = drag_reach(5, &tip, &sight).expect("the axis shows");
        assert_eq!(dragged.label, "4.50 m");
        let range = dragged.after[1]
            .number(SpotLight::NAME, &RANGE)
            .expect("a range");
        assert!((range - 3.5).abs() < 1e-5, "{range}");
    }
}
