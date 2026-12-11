//! Welding: corners closer than a tenth of a millimeter become one vertex, so that the triangles of a model share
//! their edges, across its objects too (ADR 0056), and its meshes hold each vertex once.

use std::collections::HashMap;

use fresnel_core::math::Vec3;

/// Corners closer than this are one vertex, in meters: far below what a ball feels, far above what Blender's
/// transforms and booleans leave between corners meant to meet.
const WELD_DISTANCE_M: f32 = 1.0e-4;

/// The vertices of a mesh being built: each corner given to it is a vertex already met within
/// [`WELD_DISTANCE_M`], or a new one.
#[derive(Debug, Default)]
pub(crate) struct Welder {
    positions: Vec<Vec3>,
    /// The vertices of each cell of a grid of [`WELD_DISTANCE_M`]: a vertex near a corner lies in the corner's
    /// cell or one next to it.
    cells: HashMap<[i64; 3], Vec<u32>>,
}

impl Welder {
    /// The vertex at `corner`: the first one met within [`WELD_DISTANCE_M`] of it, or a new one there. The
    /// result depends only on the order corners come in.
    pub(crate) fn vertex(&mut self, corner: Vec3) -> u32 {
        let cell = cell_of(corner);
        let mut nearest = None;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let Some(vertices) =
                        self.cells.get(&[cell[0] + dx, cell[1] + dy, cell[2] + dz])
                    else {
                        continue;
                    };
                    for &vertex in vertices {
                        let is_near = self.positions[vertex as usize].distance_squared(corner)
                            <= WELD_DISTANCE_M * WELD_DISTANCE_M;
                        if is_near && nearest.is_none_or(|first| vertex < first) {
                            nearest = Some(vertex);
                        }
                    }
                }
            }
        }
        nearest.unwrap_or_else(|| {
            let vertex = u32::try_from(self.positions.len()).expect("fewer than 2^32 vertices");
            self.positions.push(corner);
            self.cells.entry(cell).or_default().push(vertex);
            vertex
        })
    }

    /// The vertices, in the order they were met.
    pub(crate) fn into_positions(self) -> Vec<Vec3> {
        self.positions
    }
}

/// The cell of the welding grid holding `point`.
fn cell_of(point: Vec3) -> [i64; 3] {
    (point / WELD_DISTANCE_M)
        .floor()
        .to_array()
        .map(|coordinate| coordinate as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_within_the_distance_are_one_vertex() {
        let mut welder = Welder::default();
        let first = welder.vertex(Vec3::new(0.5, 0.5, 0.1));
        // Across a cell's border, as a transform's rounding leaves it.
        assert_eq!(welder.vertex(Vec3::new(0.500_01, 0.499_99, 0.1)), first);
        let apart = welder.vertex(Vec3::new(0.5, 0.5, 0.1 + 2.0 * WELD_DISTANCE_M));
        assert_ne!(apart, first);
        assert_eq!(welder.into_positions().len(), 2);
    }

    #[test]
    fn a_corner_near_several_vertices_takes_the_first_met() {
        let mut welder = Welder::default();
        let step = 0.8 * WELD_DISTANCE_M;
        let first = welder.vertex(Vec3::ZERO);
        let second = welder.vertex(Vec3::new(2.0 * step, 0.0, 0.0));
        assert_ne!(first, second);
        // Between them, within reach of both.
        assert_eq!(welder.vertex(Vec3::new(step, 0.0, 0.0)), first);
    }
}
