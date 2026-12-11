//! Closest points and first contacts between spheres, rays and triangles: plain geometry, computed with `f32`
//! addition, subtraction, multiplication, division and square root only (the determinism rules,
//! `docs/architecture/physics.md`).

use fresnel_core::math::Vec3;

/// Where on a triangle a point lies: inside its face, on one of its edges, or at one of its corners. Edge `i`
/// runs from corner `i` to corner `i + 1` (corner 0 after corner 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Feature {
    Face,
    Edge(usize),
    Corner(usize),
}

/// The point of the triangle `[a, b, c]` closest to `p`, and the feature it lies on.
///
/// Christer Ericson's method (*Real-Time Collision Detection*, 5.1.5): `p` is placed in one of the seven
/// regions the triangle's corners and edges divide space into, from the projections on its edges.
pub(super) fn closest_point(p: Vec3, [a, b, c]: [Vec3; 3]) -> (Vec3, Feature) {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, Feature::Corner(0));
    }
    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return (b, Feature::Corner(1));
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return (a + ab * (d1 / (d1 - d3)), Feature::Edge(0));
    }
    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return (c, Feature::Corner(2));
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return (a + ac * (d2 / (d2 - d6)), Feature::Edge(2));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        let along = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (b + (c - b) * along, Feature::Edge(1));
    }
    let inverse = 1.0 / (va + vb + vc);
    (a + ab * (vb * inverse) + ac * (vc * inverse), Feature::Face)
}

/// Whether `q`, a point of the plane of the triangle `corners` whose unit normal is `normal`, lies inside it or on
/// its border.
pub(super) fn is_inside(q: Vec3, corners: [Vec3; 3], normal: Vec3) -> bool {
    (0..3).all(|edge| {
        let from = corners[edge];
        let to = corners[(edge + 1) % 3];
        (to - from).cross(q - from).dot(normal) >= 0.0
    })
}

/// The earliest fraction `t` of `motion`, from 0 to 1, at which a sphere of radius `radius_m` centered on
/// `center + motion × t` touches the plane of `corners` (unit normal `normal`) from the side it starts on, and
/// the point it touches there, if that point lies inside the triangle; 0 for a sphere a rounding error inside the
/// plane, which [`WorldTriangle::sweep`](super::triangle::WorldTriangle::sweep) found not touching the triangle.
/// Nothing for a sphere moving along the plane or away from it.
pub(super) fn sweep_face(
    center: Vec3,
    radius_m: f32,
    motion: Vec3,
    corners: [Vec3; 3],
    normal: Vec3,
) -> Option<(f32, Vec3)> {
    let height = (center - corners[0]).dot(normal);
    // The normal turned towards the sphere: triangles collide on both sides.
    let (distance, towards_sphere) = if height >= 0.0 {
        (height, normal)
    } else {
        (-height, -normal)
    };
    let approach = -motion.dot(towards_sphere);
    if approach <= 0.0 {
        return None;
    }
    // A sphere the caller found not touching the triangle may still lie a rounding error inside its plane: it
    // touches it at once, or the motion would carry it through.
    let time = (distance - radius_m).max(0.0) / approach;
    if time > 1.0 {
        return None;
    }
    let point = center + motion * time - towards_sphere * radius_m;
    is_inside(point, corners, normal).then_some((time, point))
}

/// The earliest fraction `t` of `motion`, from 0 to 1, at which a sphere of radius `radius_m` centered on
/// `center + motion × t`, not touching the segment from `from` to `to` at first, touches it inside its ends, and
/// the point of the segment it touches. Its ends are corners, which [`sweep_point`] meets.
pub(super) fn sweep_segment(
    center: Vec3,
    radius_m: f32,
    motion: Vec3,
    from: Vec3,
    to: Vec3,
) -> Option<(f32, Vec3)> {
    // The center's line against the infinite cylinder of radius `radius_m` around the segment's line (Ericson,
    // 5.3.7): |(m + d t) × e|² = r² |e|², a quadratic in t.
    let edge = to - from;
    let offset = center - from;
    let edge_squared = edge.dot(edge);
    let offset_along = offset.dot(edge);
    let motion_along = motion.dot(edge);
    let a = edge_squared * motion.dot(motion) - motion_along * motion_along;
    if a <= 0.0 {
        // Moving along the segment, or not moving: only its ends can be met.
        return None;
    }
    let b = edge_squared * offset.dot(motion) - motion_along * offset_along;
    let c = edge_squared * (offset.dot(offset) - radius_m * radius_m) - offset_along * offset_along;
    let time = first_root(a, b, c)?;
    let along = (offset_along + motion_along * time) / edge_squared;
    (0.0..=1.0)
        .contains(&along)
        .then(|| (time, from + edge * along))
}

/// The earliest fraction `t` of `motion`, from 0 to 1, at which a sphere of radius `radius_m` centered on
/// `center + motion × t`, not touching `point` at first, touches it.
pub(super) fn sweep_point(center: Vec3, radius_m: f32, motion: Vec3, point: Vec3) -> Option<f32> {
    // |m + d t|² = r², a quadratic in t.
    let offset = center - point;
    let a = motion.dot(motion);
    if a <= 0.0 {
        return None;
    }
    first_root(
        a,
        offset.dot(motion),
        offset.dot(offset) - radius_m * radius_m,
    )
}

/// The smaller root of `a t² + 2 b t + c`, `a` positive, when it lies from 0 to 1 and the quadratic decreases
/// there: the moment a moving sphere starting outside a shape (`c` positive) enters it. A sphere starting a
/// rounding error inside (`c` negative), its caller having found it not touching, enters at once.
fn first_root(a: f32, b: f32, c: f32) -> Option<f32> {
    if b >= 0.0 {
        return None;
    }
    if c <= 0.0 {
        return Some(0.0);
    }
    let discriminant = b * b - a * c;
    if discriminant < 0.0 {
        return None;
    }
    let time = (-b - discriminant.sqrt()) / a;
    (0.0..=1.0).contains(&time).then_some(time)
}

/// Where the line `origin + direction × t` crosses the triangle `corners`, from either side, as `t`, if it does
/// for a `t` of 0 or more (Möller and Trumbore's method).
pub(super) fn cross_triangle(origin: Vec3, direction: Vec3, corners: [Vec3; 3]) -> Option<f32> {
    let [a, b, c] = corners;
    let ab = b - a;
    let ac = c - a;
    let p = direction.cross(ac);
    let determinant = ab.dot(p);
    if determinant == 0.0 {
        // The line runs along the triangle's plane.
        return None;
    }
    let inverse = 1.0 / determinant;
    let offset = origin - a;
    let u = offset.dot(p) * inverse;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = offset.cross(ab);
    let v = direction.dot(q) * inverse;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let time = ac.dot(q) * inverse;
    (time >= 0.0).then_some(time)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A right triangle on the ground: corners at the origin, (1, 0, 0) and (0, 1, 0), its normal up.
    const GROUND: [Vec3; 3] = [Vec3::ZERO, Vec3::X, Vec3::Y];
    /// Radius of the test spheres, and every other value of the tests: powers of two, so that results are exact.
    const RADIUS_M: f32 = 0.25;

    #[test]
    fn closest_points_lie_on_the_right_feature() {
        let cases = [
            (
                Vec3::new(0.25, 0.25, 1.0),
                Vec3::new(0.25, 0.25, 0.0),
                Feature::Face,
            ),
            (
                Vec3::new(0.5, -1.0, 0.0),
                Vec3::new(0.5, 0.0, 0.0),
                Feature::Edge(0),
            ),
            (
                Vec3::new(1.0, 1.0, 0.0),
                Vec3::new(0.5, 0.5, 0.0),
                Feature::Edge(1),
            ),
            (
                Vec3::new(-1.0, 0.5, 2.0),
                Vec3::new(0.0, 0.5, 0.0),
                Feature::Edge(2),
            ),
            (Vec3::new(-1.0, -1.0, 0.0), Vec3::ZERO, Feature::Corner(0)),
            (Vec3::new(3.0, -0.5, 0.0), Vec3::X, Feature::Corner(1)),
            (Vec3::new(-0.125, 4.0, -1.0), Vec3::Y, Feature::Corner(2)),
        ];
        for (point, closest, feature) in cases {
            assert_eq!(closest_point(point, GROUND), (closest, feature), "{point}");
        }
    }

    #[test]
    fn a_falling_sphere_meets_the_face_from_either_side() {
        let from_above = sweep_face(
            Vec3::new(0.25, 0.25, 1.25),
            RADIUS_M,
            Vec3::new(0.0, 0.0, -2.0),
            GROUND,
            Vec3::Z,
        );
        assert_eq!(from_above, Some((0.5, Vec3::new(0.25, 0.25, 0.0))));
        let from_below = sweep_face(
            Vec3::new(0.25, 0.25, -0.75),
            RADIUS_M,
            Vec3::new(0.0, 0.0, 1.0),
            GROUND,
            Vec3::Z,
        );
        assert_eq!(from_below, Some((0.5, Vec3::new(0.25, 0.25, 0.0))));
    }

    #[test]
    fn a_sphere_moving_away_or_beside_misses_the_face() {
        let center = Vec3::new(0.25, 0.25, 0.5);
        assert_eq!(sweep_face(center, RADIUS_M, Vec3::Z, GROUND, Vec3::Z), None);
        assert_eq!(sweep_face(center, RADIUS_M, Vec3::X, GROUND, Vec3::Z), None);
        let beside = Vec3::new(2.0, 2.0, 0.5);
        assert_eq!(
            sweep_face(beside, RADIUS_M, -Vec3::Z, GROUND, Vec3::Z),
            None
        );
        let too_far = Vec3::new(0.25, 0.25, 4.0);
        assert_eq!(
            sweep_face(too_far, RADIUS_M, -Vec3::Z, GROUND, Vec3::Z),
            None
        );
    }

    /// How far inside a plane, a segment or a point rounding may leave a sphere its caller found not touching.
    const ROUNDING_M: f32 = 1.0 / 1_048_576.0;

    #[test]
    fn a_sphere_a_rounding_error_inside_meets_at_once() {
        let down = -Vec3::Z;
        let on_the_face = Vec3::new(0.25, 0.25, RADIUS_M - ROUNDING_M);
        assert_eq!(
            sweep_face(on_the_face, RADIUS_M, down, GROUND, Vec3::Z).map(|(time, _)| time),
            Some(0.0)
        );
        let on_the_edge = Vec3::new(0.5, 0.0, RADIUS_M - ROUNDING_M);
        assert_eq!(
            sweep_segment(on_the_edge, RADIUS_M, down, Vec3::ZERO, Vec3::X),
            Some((0.0, Vec3::new(0.5, 0.0, 0.0)))
        );
        // Moving away, it meets nothing.
        assert_eq!(
            sweep_face(on_the_face, RADIUS_M, Vec3::Z, GROUND, Vec3::Z),
            None
        );
        assert_eq!(
            sweep_segment(on_the_edge, RADIUS_M, Vec3::Z, Vec3::ZERO, Vec3::X),
            None
        );
    }

    #[test]
    fn a_sphere_meets_a_segment_inside_its_ends() {
        let across = Vec3::new(0.0, 2.0, 0.0);
        let hit = sweep_segment(
            Vec3::new(0.5, -1.0, 0.0),
            RADIUS_M,
            across,
            Vec3::ZERO,
            Vec3::X,
        );
        assert_eq!(hit, Some((0.375, Vec3::new(0.5, 0.0, 0.0))));
        let past_the_end = sweep_segment(
            Vec3::new(1.5, -1.0, 0.0),
            RADIUS_M,
            across,
            Vec3::ZERO,
            Vec3::X,
        );
        assert_eq!(past_the_end, None);
        let along = sweep_segment(
            Vec3::new(-1.0, 0.0, 0.0),
            RADIUS_M,
            Vec3::X,
            Vec3::ZERO,
            Vec3::X,
        );
        assert_eq!(along, None);
    }

    #[test]
    fn a_sphere_meets_a_point_once_on_its_way_in() {
        let start = Vec3::new(-1.0, 0.0, 0.0);
        assert_eq!(
            sweep_point(start, RADIUS_M, Vec3::X * 2.0, Vec3::ZERO),
            Some(0.375)
        );
        // Starting inside, moving further in or out.
        let inside = Vec3::new(0.125, 0.0, 0.0);
        assert_eq!(
            sweep_point(inside, RADIUS_M, -Vec3::X, Vec3::ZERO),
            Some(0.0)
        );
        assert_eq!(sweep_point(inside, RADIUS_M, Vec3::X, Vec3::ZERO), None);
        assert_eq!(
            sweep_point(start, RADIUS_M, Vec3::X * 0.5, Vec3::ZERO),
            None
        );
        assert_eq!(sweep_point(start, RADIUS_M, -Vec3::X, Vec3::ZERO), None);
    }

    #[test]
    fn a_line_crosses_the_triangle_from_either_side() {
        let above = Vec3::new(0.25, 0.25, 3.0);
        assert_eq!(cross_triangle(above, -Vec3::Z, GROUND), Some(3.0));
        assert_eq!(
            cross_triangle(Vec3::new(0.25, 0.25, -2.0), Vec3::Z, GROUND),
            Some(2.0)
        );
        assert_eq!(cross_triangle(above, Vec3::Z, GROUND), None);
        assert_eq!(
            cross_triangle(Vec3::new(0.75, 0.75, 3.0), -Vec3::Z, GROUND),
            None
        );
        assert_eq!(cross_triangle(above, Vec3::X, GROUND), None);
    }

    #[test]
    fn points_inside_or_on_the_border_are_inside() {
        assert!(is_inside(Vec3::new(0.25, 0.25, 0.0), GROUND, Vec3::Z));
        assert!(is_inside(Vec3::new(0.5, 0.0, 0.0), GROUND, Vec3::Z));
        assert!(!is_inside(Vec3::new(0.75, 0.75, 0.0), GROUND, Vec3::Z));
    }
}
