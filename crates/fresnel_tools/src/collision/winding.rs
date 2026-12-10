//! Winding: every triangle of a connected surface turned the same way, so that neighbors agree on which side is
//! which (ADR 0056). Triangles collide on both sides: the winding only has to be consistent, and is chosen to face
//! out of closed solids, and up on open surfaces.

use std::collections::{HashMap, VecDeque};

use fresnel_core::math::{DVec3, Vec3};

/// Triangles sharing an edge, by the edge's two vertices, the lower first.
type EdgeTriangles = HashMap<(u32, u32), Vec<usize>>;

/// Turns the triangles of `triangles`, whose corners index `positions`, so that each connected surface winds one
/// way: across an edge shared by exactly two triangles, they run along it in opposite directions. A closed surface
/// then faces out of the solid it bounds, an open one up (its normals, weighted by area, point up). Edges shared
/// by three triangles or more connect nothing. Returns how many triangles were turned.
pub(super) fn make_consistent(positions: &[Vec3], triangles: &mut [[u32; 3]]) -> usize {
    let edges = edge_triangles(triangles);
    let original: Vec<[u32; 3]> = triangles.to_vec();
    let mut is_reached = vec![false; triangles.len()];
    let mut component = Vec::new();
    let mut queue = VecDeque::new();
    for seed in 0..triangles.len() {
        if is_reached[seed] {
            continue;
        }
        is_reached[seed] = true;
        component.clear();
        queue.push_back(seed);
        while let Some(triangle) = queue.pop_front() {
            component.push(triangle);
            for (a, b) in directed_edges(triangles[triangle]) {
                let [first, second] = edges[&undirected(a, b)][..] else {
                    continue;
                };
                let neighbor = if first == triangle { second } else { first };
                if is_reached[neighbor] {
                    continue;
                }
                is_reached[neighbor] = true;
                // Along the shared edge, the neighbor must run from `b` to `a`.
                if directed_edges(triangles[neighbor]).contains(&(a, b)) {
                    triangles[neighbor].swap(1, 2);
                }
                queue.push_back(neighbor);
            }
        }
        if faces_inwards(positions, triangles, &component, &edges) {
            for &triangle in &component {
                triangles[triangle].swap(1, 2);
            }
        }
    }
    triangles
        .iter()
        .zip(&original)
        .filter(|(now, before)| !same_winding(**now, **before))
        .count()
}

/// Whether the consistently wound `component` of `triangles` faces the wrong way: into the solid it closes, or
/// down if it is open.
fn faces_inwards(
    positions: &[Vec3],
    triangles: &[[u32; 3]],
    component: &[usize],
    edges: &EdgeTriangles,
) -> bool {
    let corners =
        |triangle: usize| triangles[triangle].map(|corner| positions[corner as usize].as_dvec3());
    let is_closed = component.iter().all(|&triangle| {
        directed_edges(triangles[triangle])
            .iter()
            .all(|&(a, b)| edges[&undirected(a, b)].len() == 2)
    });
    if is_closed {
        // Six times the volume enclosed, positive when the triangles face out.
        let volume: f64 = component
            .iter()
            .map(|&triangle| {
                let [a, b, c] = corners(triangle);
                a.dot(b.cross(c))
            })
            .sum();
        volume < 0.0
    } else {
        let normal: DVec3 = component
            .iter()
            .map(|&triangle| {
                let [a, b, c] = corners(triangle);
                (b - a).cross(c - a)
            })
            .sum();
        normal.z < 0.0
    }
}

/// The triangles using each edge, in the order of `triangles`.
fn edge_triangles(triangles: &[[u32; 3]]) -> EdgeTriangles {
    let mut edges = EdgeTriangles::new();
    for (index, &triangle) in triangles.iter().enumerate() {
        for (a, b) in directed_edges(triangle) {
            edges.entry(undirected(a, b)).or_default().push(index);
        }
    }
    edges
}

/// The edges of `triangle`, each from a corner to the next.
fn directed_edges([a, b, c]: [u32; 3]) -> [(u32, u32); 3] {
    [(a, b), (b, c), (c, a)]
}

fn undirected(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

/// Whether two triangles of the same corners wind the same way.
fn same_winding(triangle: [u32; 3], other: [u32; 3]) -> bool {
    directed_edges(triangle).contains(&(other[0], other[1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The corners of a unit cube: bit 0 is x, bit 1 is y, bit 2 is z.
    fn cube_positions() -> Vec<Vec3> {
        (0..8u32)
            .map(|corner| {
                Vec3::new(
                    (corner & 1) as f32,
                    (corner >> 1 & 1) as f32,
                    (corner >> 2) as f32,
                )
            })
            .collect()
    }

    /// The cube's twelve triangles, facing out.
    const CUBE: [[u32; 3]; 12] = [
        [0, 2, 1],
        [1, 2, 3],
        [4, 5, 6],
        [5, 7, 6],
        [0, 1, 4],
        [1, 5, 4],
        [2, 6, 3],
        [3, 6, 7],
        [0, 4, 2],
        [2, 4, 6],
        [1, 3, 5],
        [3, 7, 5],
    ];

    #[test]
    fn a_closed_solid_faces_out_whatever_it_was_given() {
        let positions = cube_positions();
        let mut mixed = CUBE;
        for triangle in [1, 4, 7, 8] {
            mixed[triangle].swap(1, 2);
        }
        assert_eq!(make_consistent(&positions, &mut mixed), 4);
        assert_eq!(mixed, CUBE);

        let mut inside_out = CUBE.map(|[a, b, c]| [a, c, b]);
        assert_eq!(make_consistent(&positions, &mut inside_out), 12);
        assert_eq!(inside_out, CUBE);
    }

    #[test]
    fn an_open_surface_faces_up() {
        let positions = cube_positions();
        // The cube's bottom and front wall, facing out of the cube: one open surface, facing down on the whole.
        let mut open = [CUBE[0], CUBE[1], CUBE[4], CUBE[5]];
        assert_eq!(make_consistent(&positions, &mut open), 4);
        assert_eq!(
            open,
            [CUBE[0], CUBE[1], CUBE[4], CUBE[5]].map(|[a, b, c]| [a, c, b])
        );
    }

    #[test]
    fn surfaces_apart_are_wound_apart() {
        let positions = cube_positions();
        // The top facing up, and the bottom facing up too: two open surfaces, each kept as it is.
        let mut floors = [CUBE[2], CUBE[3], [0, 1, 2], [1, 3, 2]];
        assert_eq!(make_consistent(&positions, &mut floors), 0);
    }

    #[test]
    fn edges_of_three_triangles_connect_nothing() {
        let positions = cube_positions();
        // Two walls of the cube and a fin on their shared edge, running along it as the front wall does: connected,
        // one of them would be turned.
        let mut fins = [[0, 1, 4], [0, 4, 6], [4, 0, 3]];
        let given = fins;
        assert_eq!(make_consistent(&positions, &mut fins), 0);
        assert_eq!(fins, given);
    }
}
