//! The bake: placed pieces' collision meshes turned into one set of world-space triangles, welded across their
//! seams, their edges split where a neighbor's vertex lies on them, each edge flagged active or not (ADR 0056).

use std::collections::HashMap;

use fresnel_core::math::{IVec3, Vec3};

use super::edges::{active_features, crowded_triangles};
use super::inner_faces::inner_faces;
use super::triangle::{WorldTriangle, active_bits};
use super::{PlacedMesh, SurfaceId, cells_over, ground};
use crate::cell_lists::CellLists;

/// Vertices closer than this are welded into one, in meters: pieces meeting exactly, as their sprites must, give
/// vertices a few millionths of a meter apart at most, while the test kit's closest distinct vertices are 3 mm
/// apart (the tee mat's thickness).
pub(super) const WELD_TOLERANCE_M: f32 = 0.000_5;
/// Triangles whose sides' cross product is shorter than this, in square meters, have no area to collide with:
/// welding can flatten a sliver below the weld tolerance.
const MIN_DOUBLE_AREA_M2: f32 = 1e-9;

/// The triangles of the static world, with the names of their surfaces.
pub(super) struct Baked {
    pub(super) triangles: Vec<WorldTriangle>,
    pub(super) surfaces: Vec<String>,
    /// Vertices of the pieces welded to a vertex of another piece, or of their own.
    pub(super) welded_vertices: usize,
    /// Edges split at a vertex lying on them.
    pub(super) split_edges: usize,
    /// Faces dropped because faces turned the other way cover them: pieces pressed together.
    pub(super) inner_faces: usize,
}

/// A triangle while baking: corners indexing the vertices, and its surface.
#[derive(Clone, Copy, Debug)]
struct Corners {
    corners: [u32; 3],
    surface: SurfaceId,
}

/// A vertex lying on a triangle's edge, inside its ends.
#[derive(Clone, Copy, Debug)]
struct Split {
    /// The triangle's edge: from its corner `edge` to the next.
    edge: usize,
    /// How far along the edge, from 0 at its start to 1 at its end: the order of the splits of an edge.
    along: f32,
    vertex: u32,
}

/// Bakes `pieces`, in their order.
pub(super) fn bake<'a>(pieces: impl IntoIterator<Item = PlacedMesh<'a>>) -> Baked {
    let mut surfaces = Vec::new();
    let mut positions = Vec::new();
    let mut triangles = Vec::new();
    for piece in pieces {
        place(piece, &mut surfaces, &mut positions, &mut triangles);
    }
    let welded_vertices = weld(&mut positions, &mut triangles);
    let split_edges = split_edges(&positions, &mut triangles);
    let (triangles, inner_faces) = finish(&positions, &triangles);
    Baked {
        triangles,
        surfaces,
        welded_vertices,
        split_edges,
        inner_faces,
    }
}

/// Adds the triangles of `piece`, placed in the world, to `positions` and `triangles`, its surfaces named in
/// `surfaces`.
fn place(
    piece: PlacedMesh<'_>,
    surfaces: &mut Vec<String>,
    positions: &mut Vec<Vec3>,
    triangles: &mut Vec<Corners>,
) {
    let mesh = piece.mesh;
    let first =
        u32::try_from(positions.len()).expect("a static world has fewer than 2^32 vertices");
    positions.extend(
        mesh.positions()
            .iter()
            .map(|&position| piece.position + piece.turn.apply(position)),
    );
    let ids: Vec<SurfaceId> = mesh
        .surfaces()
        .iter()
        .map(|name| surface_id(surfaces, name))
        .collect();
    triangles.extend(mesh.triangles().iter().map(|triangle| Corners {
        corners: triangle.corners.map(|corner| first + corner),
        surface: ids[usize::from(triangle.surface)],
    }));
}

/// The id of the surface `name` among `surfaces`, added at their end if it is new.
fn surface_id(surfaces: &mut Vec<String>, name: &str) -> SurfaceId {
    let index = surfaces
        .iter()
        .position(|known| known == name)
        .unwrap_or_else(|| {
            surfaces.push(name.to_owned());
            surfaces.len() - 1
        });
    // Lossless: a static world's surfaces are those of its meshes, each of which names fewer than 2^16, and
    // a game lists a handful.
    SurfaceId(u16::try_from(index).expect("a static world has fewer than 2^16 surfaces"))
}

/// Welds the vertices closer than [`WELD_TOLERANCE_M`]: each takes the place of the first vertex near it, in
/// their order. Triangles left with a repeated corner are dropped. Returns how many vertices were welded.
fn weld(positions: &mut Vec<Vec3>, triangles: &mut Vec<Corners>) -> usize {
    // Vertices by cube of space of the tolerance's side: a vertex near another lies in its cube or a neighbor.
    let cube_of = |position: Vec3| (position / WELD_TOLERANCE_M).floor().as_ivec3();
    let mut by_cube: HashMap<_, Vec<u32>> = HashMap::new();
    let mut kept: Vec<Vec3> = Vec::with_capacity(positions.len());
    let remap: Vec<u32> = positions
        .iter()
        .map(|&position| {
            let cube = cube_of(position);
            let near = neighbor_cubes(cube)
                .filter_map(|neighbor| by_cube.get(&neighbor))
                .flatten()
                .copied()
                .find(|&other| {
                    kept[other as usize].distance_squared(position)
                        <= WELD_TOLERANCE_M * WELD_TOLERANCE_M
                });
            near.unwrap_or_else(|| {
                // Lossless: there are fewer kept vertices than vertices, indexed as `u32`.
                let index = kept.len() as u32;
                kept.push(position);
                by_cube.entry(cube).or_default().push(index);
                index
            })
        })
        .collect();
    let welded = positions.len() - kept.len();
    *positions = kept;
    triangles.retain_mut(|triangle| {
        triangle.corners = triangle.corners.map(|corner| remap[corner as usize]);
        let [a, b, c] = triangle.corners;
        a != b && b != c && c != a
    });
    welded
}

/// The 27 cubes around `cube`, itself included, in a fixed order.
fn neighbor_cubes(cube: IVec3) -> impl Iterator<Item = IVec3> {
    (-1..=1).flat_map(move |z| {
        (-1..=1).flat_map(move |y| (-1..=1).map(move |x| cube + IVec3::new(x, y, z)))
    })
}

/// Splits each triangle's edges at the vertices lying on them, inside their ends: a piece's edge along which its
/// neighbor has more vertices than it does (a T-junction) then shares them, so that every edge of a seam borders
/// two triangles. Returns how many edges were split.
fn split_edges(positions: &[Vec3], triangles: &mut Vec<Corners>) -> usize {
    if triangles.is_empty() {
        return 0;
    }
    let (min, max) = bounds(positions);
    let cells = cells_over(min, max);
    let vertices = CellLists::new(cells, positions.len(), |vertex| {
        let point = ground(positions[vertex]);
        cells.covering(point, point)
    });
    let mut split = Vec::with_capacity(triangles.len());
    let mut split_edges = 0;
    let mut splits = Vec::new();
    for triangle in triangles.iter() {
        splits.clear();
        for edge in 0..3 {
            let from = triangle.corners[edge];
            let to = triangle.corners[(edge + 1) % 3];
            let before = splits.len();
            splits.extend(vertices_on_edge(&vertices, positions, from, to).map(
                |(along, vertex)| Split {
                    edge,
                    along,
                    vertex,
                },
            ));
            split_edges += usize::from(splits.len() > before);
        }
        splits.sort_by(|a, b| {
            a.edge
                .cmp(&b.edge)
                .then(a.along.total_cmp(&b.along))
                .then(a.vertex.cmp(&b.vertex))
        });
        split_triangle(triangle.corners, triangle.surface, &splits, &mut split);
    }
    *triangles = split;
    split_edges
}

/// The vertices lying on the segment between the vertices `from` and `to`, closer to it than the weld tolerance
/// and inside its ends, with how far along it they lie, from 0 at `from` to 1 at `to`.
fn vertices_on_edge<'a>(
    vertices: &'a CellLists,
    positions: &'a [Vec3],
    from: u32,
    to: u32,
) -> impl Iterator<Item = (f32, u32)> + 'a {
    let start = positions[from as usize];
    let end = positions[to as usize];
    let edge = end - start;
    let length_squared = edge.length_squared();
    let margin = Vec3::splat(WELD_TOLERANCE_M);
    let rect = vertices.cells().covering(
        ground(start.min(end) - margin),
        ground(start.max(end) + margin),
    );
    rect.rows
        .flat_map(move |row| rect.columns.clone().map(move |column| (column, row)))
        .flat_map(|(column, row)| vertices.items(column, row).iter().copied())
        .filter(move |&vertex| vertex != from && vertex != to)
        .filter_map(move |vertex| {
            let offset = positions[vertex as usize] - start;
            let along = offset.dot(edge) / length_squared;
            let is_on_edge = along > 0.0
                && along < 1.0
                && (offset - edge * along).length_squared() <= WELD_TOLERANCE_M * WELD_TOLERANCE_M;
            is_on_edge.then_some((along, vertex))
        })
}

/// Adds the triangle `corners` to `out`, split at `splits`, sorted by edge then along it: each split cuts the
/// triangle in two from its vertex to the opposite corner, both halves wound as the triangle was.
fn split_triangle(corners: [u32; 3], surface: SurfaceId, splits: &[Split], out: &mut Vec<Corners>) {
    let Some((first, rest)) = splits.split_first() else {
        out.push(Corners { corners, surface });
        return;
    };
    let edge = first.edge;
    let (start, end, opposite) = (
        corners[edge],
        corners[(edge + 1) % 3],
        corners[(edge + 2) % 3],
    );
    // The halves' edges, numbered from the split's edge: (start, split, opposite) keeps the edge from the
    // opposite corner back to the start, its edge 2; (split, end, opposite) the rest of the split edge, its edge
    // 0, and the edge from the end to the opposite corner, its edge 1. The splits stay sorted: those of `rest`
    // are on `edge` or after it.
    let mut before = Vec::new();
    let mut after = Vec::new();
    for split in rest {
        match (split.edge + 3 - edge) % 3 {
            2 => before.push(Split { edge: 2, ..*split }),
            relative => after.push(Split {
                edge: relative,
                ..*split
            }),
        }
    }
    split_triangle([start, first.vertex, opposite], surface, &before, out);
    split_triangle([first.vertex, end, opposite], surface, &after, out);
}

/// The lowest and highest corner of the box around `positions`, not empty.
fn bounds(positions: &[Vec3]) -> (Vec3, Vec3) {
    positions.iter().fold(
        (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
        |(min, max), &position| (min.min(position), max.max(position)),
    )
}

/// The world's triangles: placed, with their normals and active edges; those without area and those inside
/// dropped. Returns them, and how many were inside.
fn finish(positions: &[Vec3], triangles: &[Corners]) -> (Vec<WorldTriangle>, usize) {
    let mut kept: Vec<Corners> = Vec::with_capacity(triangles.len());
    let mut normals = Vec::with_capacity(triangles.len());
    for triangle in triangles {
        let [a, b, c] = triangle.corners.map(|corner| positions[corner as usize]);
        let cross = (b - a).cross(c - a);
        let length_squared = cross.length_squared();
        if length_squared > MIN_DOUBLE_AREA_M2 * MIN_DOUBLE_AREA_M2 {
            kept.push(*triangle);
            normals.push(cross / length_squared.sqrt());
        }
    }
    let placed = |triangle: &Corners| triangle.corners.map(|corner| positions[corner as usize]);
    let corners: Vec<[Vec3; 3]> = kept.iter().map(placed).collect();
    let indices: Vec<[u32; 3]> = kept.iter().map(|triangle| triangle.corners).collect();
    let inner = inner_faces(
        &corners,
        &normals,
        &crowded_triangles(&indices),
        WELD_TOLERANCE_M,
    );
    let inner_count = inner.iter().filter(|&&is_inner| is_inner).count();
    let mut is_inner = inner.into_iter();
    let (kept, normals): (Vec<Corners>, Vec<Vec3>) = kept
        .into_iter()
        .zip(normals)
        .filter(|_| !is_inner.next().expect("one flag per triangle"))
        .unzip();
    let indices: Vec<[u32; 3]> = kept.iter().map(|triangle| triangle.corners).collect();
    let features = active_features(&indices, &normals, positions.len());
    let triangles = kept
        .iter()
        .zip(normals)
        .zip(features)
        .map(|((triangle, normal), (edges, vertices))| WorldTriangle {
            corners: placed(triangle),
            normal,
            active: active_bits(edges, vertices),
            surface: triangle.surface,
        })
        .collect();
    (triangles, inner_count)
}
