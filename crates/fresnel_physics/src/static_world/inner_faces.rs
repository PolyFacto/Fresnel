//! Faces inside the static world: where two pieces are pressed together at a seam, the side of one covers the
//! side of the other, turned the other way. Both are inside the course, where no ball goes; left in, the edge
//! they make with the felt above them would be shared by four triangles, and a ball would bump over every seam.

use std::cmp::Ordering;

use fresnel_core::math::{Vec2, Vec3};

/// Cosine of the largest angle between a face's normal and the reverse of another's for the two to face each
/// other: as for an inactive edge, 1°.
const FACING_COS: f32 = 0.999_847_7;
/// Share of a face's area that faces turned the other way must cover for it to be inside: all of it, but for
/// rounding.
const COVERED_SHARE: f32 = 0.999;

/// Which of `triangles` (corners as positions, unit normals `normals`) are inside: covered whole by faces of the
/// same plane, within `tolerance_m`, turned the other way. Only those `is_crowded` are looked at, those with an
/// edge shared by more than two triangles: elsewhere, a face inside changes nothing to what a ball feels.
pub(super) fn inner_faces(
    corners: &[[Vec3; 3]],
    normals: &[Vec3],
    is_crowded: &[bool],
    tolerance_m: f32,
) -> Vec<bool> {
    // The faces by plane: those facing each other are in the same plane, turned opposite ways.
    let mut planes: Vec<(Plane, usize)> = (0..corners.len())
        .map(|index| (Plane::new(corners[index][0], normals[index]), index))
        .collect();
    planes.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    let bounds: Vec<(Vec3, Vec3)> = corners
        .iter()
        .map(|&[a, b, c]| (a.min(b).min(c), a.max(b).max(c)))
        .collect();
    let faces = Faces {
        corners,
        normals,
        bounds: &bounds,
        tolerance_m,
    };
    (0..corners.len())
        .map(|index| {
            if !is_crowded[index] {
                return false;
            }
            let plane = Plane::new(corners[index][0], normals[index]);
            let facing = plane.facing(tolerance_m);
            let first = planes.partition_point(|(other, _)| other.cmp(&facing.0) == Ordering::Less);
            let candidates = planes[first..]
                .iter()
                .take_while(|(other, _)| other.cmp(&facing.1) != Ordering::Greater)
                .map(|&(_, other)| other)
                .filter(|&other| faces.are_facing(index, other));
            let projection = Projection::new(normals[index]);
            let face = corners[index].map(|corner| projection.apply(corner));
            let mut covered = 0.0;
            let mut is_facing_any = false;
            for other in candidates {
                is_facing_any = true;
                covered += overlap(face, corners[other].map(|corner| projection.apply(corner)));
            }
            // Twice the areas on both sides: the projection scales them alike.
            let [a, b, c] = corners[index];
            let area = (b - a).cross(c - a).length() * projection.scale(normals[index]);
            is_facing_any && covered >= COVERED_SHARE * area
        })
        .collect()
}

/// The plane of a face, in an order that brings the faces of a plane turned the same way together: the axis
/// its normal points along most, which way it points along it, and the plane's offset along that axis.
#[derive(Clone, Copy, Debug)]
struct Plane {
    axis: usize,
    is_positive: bool,
    /// Where the plane crosses its axis.
    offset: f32,
}

impl Plane {
    fn new(corner: Vec3, normal: Vec3) -> Self {
        let axis = Projection::new(normal).axis;
        Self {
            axis,
            is_positive: normal[axis] >= 0.0,
            offset: normal.dot(corner) / normal[axis],
        }
    }

    /// The first and last planes in which faces facing this one lie: turned the other way, crossing the axis
    /// within `tolerance_m`. Faces pressed together share their plane, but for rounding.
    fn facing(self, tolerance_m: f32) -> (Self, Self) {
        let turned = |offset| Self {
            is_positive: !self.is_positive,
            offset,
            ..self
        };
        (
            turned(self.offset - tolerance_m),
            turned(self.offset + tolerance_m),
        )
    }

    fn cmp(&self, other: &Self) -> Ordering {
        self.axis
            .cmp(&other.axis)
            .then(self.is_positive.cmp(&other.is_positive))
            .then(self.offset.total_cmp(&other.offset))
    }
}

/// The faces of the world, as [`inner_faces`] looks at them.
struct Faces<'a> {
    corners: &'a [[Vec3; 3]],
    normals: &'a [Vec3],
    /// The lowest and highest corner of each face's box.
    bounds: &'a [(Vec3, Vec3)],
    tolerance_m: f32,
}

impl Faces<'_> {
    /// Whether the faces `index` and `other` overlap, turned opposite ways, `other` in the plane of `index`.
    fn are_facing(&self, index: usize, other: usize) -> bool {
        let tolerance_m = self.tolerance_m;
        let (low, high) = self.bounds[index];
        let (other_low, other_high) = self.bounds[other];
        let normal = self.normals[index];
        let origin = self.corners[index][0];
        (other_low - high).max_element() <= tolerance_m
            && (low - other_high).max_element() <= tolerance_m
            && normal.dot(self.normals[other]) <= -FACING_COS
            && self.corners[other]
                .iter()
                .all(|&corner| (corner - origin).dot(normal).abs() <= tolerance_m)
    }
}

/// A plane seen along the axis its normal points along most: two coordinates out of three.
struct Projection {
    /// The axis left out.
    axis: usize,
}

impl Projection {
    fn new(normal: Vec3) -> Self {
        let size = normal.abs();
        let axis = if size.x >= size.y && size.x >= size.z {
            0
        } else if size.y >= size.z {
            1
        } else {
            2
        };
        Self { axis }
    }

    fn apply(&self, point: Vec3) -> Vec2 {
        match self.axis {
            0 => Vec2::new(point.y, point.z),
            1 => Vec2::new(point.z, point.x),
            _ => Vec2::new(point.x, point.y),
        }
    }

    /// How much the projection shrinks the areas of the plane of `normal`, a unit vector.
    fn scale(&self, normal: Vec3) -> f32 {
        normal[self.axis].abs()
    }
}

/// Most corners of a triangle clipped by the three edges of another: each edge adds one at most.
const MAX_CLIPPED_CORNERS: usize = 6;

/// A convex polygon of the plane, of at most [`MAX_CLIPPED_CORNERS`] corners, without allocating.
#[derive(Clone, Copy)]
struct Polygon {
    corners: [Vec2; MAX_CLIPPED_CORNERS],
    len: usize,
}

impl Polygon {
    fn corners(&self) -> &[Vec2] {
        &self.corners[..self.len]
    }

    fn push(&mut self, corner: Vec2) {
        self.corners[self.len] = corner;
        self.len += 1;
    }
}

/// Twice the area that the triangles `face` and `other` of a plane have in common: `face` clipped by each edge of
/// `other`, which is convex (Sutherland and Hodgman's method).
fn overlap(face: [Vec2; 3], other: [Vec2; 3]) -> f32 {
    // Which side of `other`'s edges its inside lies on, by its winding.
    let winding = (other[1] - other[0]).perp_dot(other[2] - other[0]);
    let mut polygon = Polygon {
        corners: [Vec2::ZERO; MAX_CLIPPED_CORNERS],
        len: 0,
    };
    face.into_iter().for_each(|corner| polygon.push(corner));
    for edge in 0..3 {
        let from = other[edge];
        let to = other[(edge + 1) % 3];
        let side = |point: Vec2| (to - from).perp_dot(point - from) * winding;
        let mut clipped = Polygon { len: 0, ..polygon };
        let corners = polygon.corners();
        for (index, &point) in corners.iter().enumerate() {
            let next = corners[(index + 1) % corners.len()];
            let (point_side, next_side) = (side(point), side(next));
            if point_side >= 0.0 {
                clipped.push(point);
            }
            if (point_side >= 0.0) != (next_side >= 0.0) {
                clipped.push(point + (next - point) * (point_side / (point_side - next_side)));
            }
        }
        polygon = clipped;
        if polygon.len == 0 {
            return 0.0;
        }
    }
    // The shoelace formula.
    let corners = polygon.corners();
    corners
        .iter()
        .zip(corners.iter().cycle().skip(1))
        .map(|(point, next)| point.perp_dot(*next))
        .sum::<f32>()
        .abs()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOLERANCE_M: f32 = 0.000_5;

    /// The two triangles of the unit square of the plane x = `x`, from (y, z) = (0, 0) to (1, 1), facing +X or
    /// -X, cut along one diagonal or the other.
    fn square(x: f32, faces_positive: bool, other_diagonal: bool) -> Vec<[Vec3; 3]> {
        let corner = |y: f32, z: f32| Vec3::new(x, y, z);
        let [a, b, c, d] = [
            corner(0.0, 0.0),
            corner(1.0, 0.0),
            corner(1.0, 1.0),
            corner(0.0, 1.0),
        ];
        let triangles = if other_diagonal {
            [[a, b, d], [b, c, d]]
        } else {
            [[a, b, c], [a, c, d]]
        };
        triangles
            .into_iter()
            .map(|[a, b, c]| if faces_positive { [a, b, c] } else { [a, c, b] })
            .collect()
    }

    fn normals(corners: &[[Vec3; 3]]) -> Vec<Vec3> {
        corners
            .iter()
            .map(|[a, b, c]| (*b - *a).cross(*c - *a).normalize())
            .collect()
    }

    #[test]
    fn faces_pressed_together_are_inside_however_cut() {
        let mut corners = square(0.0, true, false);
        corners.extend(square(0.0, false, true));
        let inner = inner_faces(
            &corners,
            &normals(&corners),
            &vec![true; corners.len()],
            TOLERANCE_M,
        );
        assert_eq!(inner, [true; 4]);
    }

    #[test]
    fn faces_turned_alike_or_apart_are_not() {
        let mut corners = square(0.0, true, false);
        corners.extend(square(0.0, true, true));
        corners.extend(square(0.01, false, false));
        let inner = inner_faces(
            &corners,
            &normals(&corners),
            &vec![true; corners.len()],
            TOLERANCE_M,
        );
        assert_eq!(inner, [false; 6]);
    }

    #[test]
    fn a_face_covered_in_part_is_not_inside() {
        let mut corners = square(0.0, true, false);
        let half: Vec<[Vec3; 3]> = square(0.0, false, false)
            .into_iter()
            .map(|triangle| triangle.map(|corner| corner * Vec3::new(1.0, 1.0, 0.5)))
            .collect();
        corners.extend(half);
        let inner = inner_faces(
            &corners,
            &normals(&corners),
            &vec![true; corners.len()],
            TOLERANCE_M,
        );
        // The half-high wall is covered by the square; the square is not by the half.
        assert_eq!(inner, [false, false, true, true]);
    }

    #[test]
    fn overlap_is_the_common_area() {
        let square_half = [Vec2::ZERO, Vec2::X, Vec2::ONE];
        let other_half = [Vec2::ZERO, Vec2::ONE, Vec2::Y];
        assert_eq!(overlap(square_half, square_half), 1.0);
        assert_eq!(overlap(square_half, other_half), 0.0);
        let reversed = [Vec2::ZERO, Vec2::ONE, Vec2::X];
        assert_eq!(overlap(square_half, reversed), 1.0);
    }
}
