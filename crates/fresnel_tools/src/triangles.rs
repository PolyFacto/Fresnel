//! What the meshes the tool writes (a model's collision, its shadow) share: corners welded, degenerate triangles
//! dropped, the vertices left compacted.

mod weld;

use fresnel_core::math::Vec3;

pub(crate) use weld::Welder;

/// Triangles smaller than this are dropped, in square meters: a hundredth of a square millimeter, slivers left by
/// booleans, which no ball can touch and no shadow shows.
const MIN_TRIANGLE_AREA_M2: f32 = 1.0e-8;

/// Whether two corners of a triangle were welded into one.
pub(crate) fn is_collapsed([a, b, c]: [u32; 3]) -> bool {
    a == b || b == c || c == a
}

/// Whether the triangle of `corners`, indices into `positions`, is smaller than [`MIN_TRIANGLE_AREA_M2`]: too
/// thin for a ball to touch or a shadow to show.
pub(crate) fn is_sliver(positions: &[Vec3], corners: [u32; 3]) -> bool {
    let [a, b, c] = corners.map(|corner| positions[corner as usize]);
    let twice_area = (b - a).cross(c - a).length();
    twice_area < 2.0 * MIN_TRIANGLE_AREA_M2
}

/// The vertices of `positions` that `triangles` use, in the order they first use them, with the triangles'
/// corners renumbered.
pub(crate) fn compact(positions: &[Vec3], triangles: &mut [[u32; 3]]) -> Vec<Vec3> {
    let mut renumbered = vec![None; positions.len()];
    let mut used = Vec::new();
    for corner in triangles.iter_mut().flatten() {
        *corner = *renumbered[*corner as usize].get_or_insert_with(|| {
            used.push(positions[*corner as usize]);
            u32::try_from(used.len() - 1).expect("fewer than 2^32 vertices")
        });
    }
    used
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapsed_and_thin_triangles_are_told_apart() {
        assert!(is_collapsed([0, 1, 0]));
        assert!(!is_collapsed([0, 1, 2]));
        let positions = [Vec3::ZERO, Vec3::X, Vec3::new(1.0, 1.0e-9, 0.0), Vec3::Y];
        assert!(is_sliver(&positions, [0, 1, 2]));
        assert!(!is_sliver(&positions, [0, 1, 3]));
    }

    #[test]
    fn only_the_vertices_used_are_kept_in_the_order_met() {
        let positions = [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z];
        let mut triangles = [[3, 1, 2]];
        let kept = compact(&positions, &mut triangles);
        assert_eq!(kept, [Vec3::Z, Vec3::X, Vec3::Y]);
        assert_eq!(triangles, [[0, 1, 2]]);
    }
}
