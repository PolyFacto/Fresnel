//! Which edges and corners of the static world are real: those a ball pivots over. An edge between two
//! triangles meeting at a few degrees or less, a seam or a quad's diagonal, is not (ADR 0056).

use fresnel_core::math::Vec3;

/// Cosine of the largest angle between the normals of two triangles sharing an edge for which that edge is
/// inactive: 1°. Measured on the test kit's hole: its welded seams and the diagonals of its quads meet at 0.03° at
/// most, while its gentlest real edges, the foot and top of the slope, make 5.7°. A ball crossing an edge at an
/// angle below this one takes the triangle's normal there: it never feels the bend, which stays well below what
/// a player could see.
const INACTIVE_EDGE_COS: f32 = 0.999_847_7;

/// One side of an edge: a triangle's edge between two vertices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct EdgeSide {
    /// The edge's vertices, the lower index first: the key that brings the sides of an edge together.
    vertices: (u32, u32),
    triangle: u32,
    /// The triangle's edge: from its corner `edge` to the next.
    edge: u8,
    /// Whether the triangle runs along it from the lower vertex to the higher one.
    is_forward: bool,
}

/// The sides of every edge of `triangles`, sorted so that the sides of an edge follow each other.
fn sorted_sides(triangles: &[[u32; 3]]) -> Vec<EdgeSide> {
    let mut sides: Vec<EdgeSide> = Vec::with_capacity(triangles.len() * 3);
    for (triangle, corners) in triangles.iter().enumerate() {
        for edge in 0..3 {
            let (from, to) = (corners[edge], corners[(edge + 1) % 3]);
            sides.push(EdgeSide {
                vertices: (from.min(to), from.max(to)),
                // Lossless: triangles index their vertices as `u32`, and have fewer than them.
                triangle: triangle as u32,
                edge: edge as u8,
                is_forward: from < to,
            });
        }
    }
    // Every field breaks ties: the order, and so what follows from it, depends on the triangles only.
    sides.sort_unstable();
    sides
}

/// The sides of each edge of `triangles`.
fn edges(sides: &[EdgeSide]) -> impl Iterator<Item = &[EdgeSide]> {
    sides.chunk_by(|a, b| a.vertices == b.vertices)
}

/// Which of `triangles` have an edge shared by more than two triangles: where faces inside the world may be.
pub(super) fn crowded_triangles(triangles: &[[u32; 3]]) -> Vec<bool> {
    let mut is_crowded = vec![false; triangles.len()];
    for edge in edges(&sorted_sides(triangles)).filter(|edge| edge.len() > 2) {
        for side in edge {
            is_crowded[side.triangle as usize] = true;
        }
    }
    is_crowded
}

/// Which edges and corners of each triangle are active, the triangles' corners indexing `vertex_count`
/// vertices, with `normals` their unit normals: an edge bordering a single triangle, more than two, or two whose
/// normals differ by more than [`INACTIVE_EDGE_COS`] is active; a vertex is active when one of its edges is.
pub(super) fn active_features(
    triangles: &[[u32; 3]],
    normals: &[Vec3],
    vertex_count: usize,
) -> Vec<([bool; 3], [bool; 3])> {
    let mut edge_flags = vec![[true; 3]; triangles.len()];
    let mut is_vertex_active = vec![false; vertex_count];
    for edge in edges(&sorted_sides(triangles)) {
        let is_active = match edge {
            [first, second] => !is_flat(first, second, normals),
            _ => true,
        };
        for side in edge {
            edge_flags[side.triangle as usize][usize::from(side.edge)] = is_active;
        }
        if is_active {
            is_vertex_active[edge[0].vertices.0 as usize] = true;
            is_vertex_active[edge[0].vertices.1 as usize] = true;
        }
    }
    triangles
        .iter()
        .zip(edge_flags)
        .map(|(corners, edges)| {
            (
                edges,
                corners.map(|vertex| is_vertex_active[vertex as usize]),
            )
        })
        .collect()
}

/// Whether the two triangles of an edge meet at a few degrees or less, seen from either side.
fn is_flat(first: &EdgeSide, second: &EdgeSide, normals: &[Vec3]) -> bool {
    let first_normal = normals[first.triangle as usize];
    let second_normal = normals[second.triangle as usize];
    // Triangles wound alike run along their shared edge in opposite directions; otherwise, one of them is
    // turned over, and so is its normal.
    let second_normal = if first.is_forward == second.is_forward {
        -second_normal
    } else {
        second_normal
    };
    first_normal.dot(second_normal) >= INACTIVE_EDGE_COS
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unit square on the ground cut along its diagonal, `fold`ed up along that diagonal by raising its last
    /// corner: its two triangles share the edge from vertex 0 to vertex 2.
    fn folded_square(fold_m: f32, second: [u32; 3]) -> (Vec<[u32; 3]>, Vec<Vec3>) {
        let vertices = [
            Vec3::ZERO,
            Vec3::X,
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(0.0, 1.0, fold_m),
        ];
        let triangles = vec![[0, 1, 2], second];
        let normals = triangles
            .iter()
            .map(|corners: &[u32; 3]| {
                let [a, b, c] = corners.map(|vertex| vertices[vertex as usize]);
                (b - a).cross(c - a).normalize()
            })
            .collect();
        (triangles, normals)
    }

    #[test]
    fn a_flat_diagonal_is_inactive_and_the_border_active() {
        let (triangles, normals) = folded_square(0.0, [0, 2, 3]);
        let features = active_features(&triangles, &normals, 4);
        assert_eq!(features[0], ([true, true, false], [true; 3]));
        assert_eq!(features[1], ([false, true, true], [true; 3]));
    }

    #[test]
    fn a_fold_is_active() {
        let (triangles, normals) = folded_square(0.1, [0, 2, 3]);
        let features = active_features(&triangles, &normals, 4);
        assert_eq!(features[0].0, [true; 3]);
    }

    #[test]
    fn a_triangle_turned_over_still_lies_flat() {
        let (triangles, normals) = folded_square(0.0, [0, 3, 2]);
        let features = active_features(&triangles, &normals, 4);
        assert_eq!(features[0].0, [true, true, false]);
    }

    #[test]
    fn triangles_on_an_edge_of_more_than_two_are_crowded() {
        // A fin standing on the square's diagonal: three triangles on the edge from vertex 0 to vertex 2.
        let triangles = [[0, 1, 2], [0, 2, 3], [0, 2, 4], [1, 5, 2]];
        assert_eq!(crowded_triangles(&triangles), [true, true, true, false]);
    }

    #[test]
    fn a_vertex_whose_edges_are_all_inactive_is_inactive() {
        // A fan of four flat triangles around a center vertex, 4: its edges are all shared and flat.
        let vertices = [
            Vec3::new(-1.0, -1.0, 0.0),
            Vec3::new(1.0, -1.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(-1.0, 1.0, 0.0),
        ];
        let triangles: Vec<[u32; 3]> = (0..4).map(|side| [side, (side + 1) % 4, 4]).collect();
        let center = Vec3::ZERO;
        let normals: Vec<Vec3> = triangles
            .iter()
            .map(|&[a, b, _]| {
                (vertices[b as usize] - vertices[a as usize])
                    .cross(center - vertices[a as usize])
                    .normalize()
            })
            .collect();
        let features = active_features(&triangles, &normals, 5);
        for (edges, corners) in features {
            assert_eq!(edges, [true, false, false]);
            assert_eq!(corners, [true, true, false]);
        }
    }
}
