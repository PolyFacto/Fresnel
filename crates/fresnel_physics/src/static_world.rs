//! The static world: the placed pieces of a level baked into one set of triangles, and the queries a moving
//! sphere (the ball) and a ray (the cursor) make against it (ADR 0056).
//!
//! # Determinism
//!
//! The same pieces, in the same order, give the same world, and the same query on it gives the same answer, bit
//! for bit, on every machine of the targets: the bake and the queries compute with `f32` addition, subtraction,
//! multiplication, division and square root only, which IEEE 754 rounds the same on every x86-64 CPU, besides
//! operations that do not round (comparisons, minimum and maximum, `floor`, conversions to integers). Never a
//! standard transcendental function (`sin`, `cos`, `exp`, `powf`, `atan2`…), which comes from each platform's C
//! library, nor `mul_add` or an approximate SIMD instruction, which differ between CPUs; no order taken from a
//! hash map. Code added here follows the same rules (`docs/architecture/physics.md#determinism-rules`).

mod bake;
mod edges;
mod geometry;
mod inner_faces;
mod triangle;

use fresnel_app::Turn;
use fresnel_assets::CollisionMesh;
use fresnel_core::math::{Ray, Vec3};
use fresnel_core::profile_scope;
use fresnel_ecs::Resource;

use crate::GroundPoint;
use crate::cell_lists::CellLists;
use crate::cells::Cells;
use triangle::WorldTriangle;

/// Side of the cells of the static world's grid, in meters: a quarter of a tile of the test kit, so that a
/// ball's query looks at one or a few cells listing a few triangles each.
const CELL_SIDE_M: f32 = 0.25;
/// Most cells of the static world's grid: past it, cells grow, so that a level spread over kilometers, by mistake
/// or not, never takes more than a few megabytes of grid.
const MAX_CELLS: usize = 1 << 20;

/// A surface of the static world (felt, wood, stone…), as its triangles name it: an index into its surfaces,
/// whose names [`StaticWorld::surface_name`] gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SurfaceId(u16);

impl SurfaceId {
    /// Its index among the world's surfaces, as [`StaticWorld::surface_names`] lists them.
    pub(crate) fn index(self) -> usize {
        usize::from(self.0)
    }
}

/// Where a sphere touches the static world: on a triangle, at a point, along a normal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    /// The point of the triangle closest to the sphere's center, in meters.
    pub point: Vec3,
    /// Unit normal of the contact, from the triangle towards the sphere: the direction pushing the sphere out.
    /// The direction from the point to the sphere's center on a triangle's face, or on a real edge or corner;
    /// the triangle's normal on an edge where it meets its neighbor at a few degrees or less, a seam or a quad's
    /// diagonal, so that a rolling ball never feels it.
    pub normal: Vec3,
    /// How far the sphere reaches into the triangle along the normal, in meters: 0 when it only touches it.
    pub depth_m: f32,
    /// What the triangle is made of.
    pub surface: SurfaceId,
}

/// The first place a moving sphere touches the static world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SweepHit {
    /// How far along its motion the sphere touches the world, from 0 (where it starts) to 1 (the whole motion).
    pub time: f32,
    /// The point of the world it touches, in meters.
    pub point: Vec3,
    /// Unit normal of the contact, from the world towards the sphere, as for a [`Contact`]. The sphere moves
    /// against it.
    pub normal: Vec3,
    /// What the triangle it touches is made of.
    pub surface: SurfaceId,
}

impl SweepHit {
    /// The earlier of two hits; the first one on a tie.
    fn first(self, other: Self) -> Self {
        if other.time < self.time { other } else { self }
    }
}

/// Where a ray meets the static world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayHit {
    /// From the ray's origin to the hit, in meters.
    pub distance_m: f32,
    /// The point of the world it meets, in meters.
    pub point: Vec3,
    /// Unit normal of the triangle it meets, turned towards the ray's origin.
    pub normal: Vec3,
    /// What the triangle it meets is made of.
    pub surface: SurfaceId,
}

/// A collision mesh placed in the world: a piece of the static world.
#[derive(Clone, Copy, Debug)]
pub struct PlacedMesh<'a> {
    /// The piece's collision, in its model's space.
    pub mesh: &'a CollisionMesh,
    /// Where the model's origin stands, in meters.
    pub position: Vec3,
    /// How the model is turned about its origin: exactly, by quarter turns.
    pub turn: Turn,
}

impl PlacedMesh<'_> {
    /// Where `point`, in meters in the model's space, stands in the world.
    #[must_use]
    pub fn place(&self, point: Vec3) -> Vec3 {
        self.position + self.turn.apply(point)
    }

    /// Each triangle of the mesh with its corners in the world, in meters, and the name of its surface: what the
    /// bake welds, and what debug views draw.
    pub fn triangles(&self) -> impl Iterator<Item = ([Vec3; 3], &str)> + '_ {
        self.mesh.triangles().iter().map(|triangle| {
            (
                self.mesh.corners(triangle).map(|corner| self.place(corner)),
                self.mesh.surface(triangle),
            )
        })
    }
}

/// What a [`StaticWorld::bake`] made of its pieces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BakeSummary {
    /// Pieces baked.
    pub pieces: usize,
    /// Triangles of the world.
    pub triangles: usize,
    /// Vertices welded to a vertex nearer than half a millimeter, mostly across the seams between pieces.
    pub welded_vertices: usize,
    /// Edges split where another piece's vertex lies on them.
    pub split_edges: usize,
    /// Faces left out because a face turned the other way covers them: the sides of two pieces pressed together
    /// at a seam, inside the course.
    pub inner_faces: usize,
}

/// The collision of a level's static pieces (a course, its walls), as one set of triangles in world space: a
/// resource of the simulation, which [`add_static_world`](crate::add_static_world) bakes again whenever a piece
/// is placed, moved, turned, removed or reloaded.
///
/// [`bake`](Self::bake) gathers the pieces' triangles. Vertices closer than half a millimeter are welded, and
/// an edge on which another vertex lies is split there, so that the triangles along a seam between two pieces
/// share their edges. An edge is **active** when it borders a single triangle, or when its two triangles meet at
/// more than a degree: a contact there pushes the sphere away from the edge, so that a ball pivots over the top
/// of a ramp. A contact on an inactive edge, or on a corner whose edges are all inactive, takes the triangle's
/// normal instead: a ball rolls across a seam or a quad's diagonal without a bump.
///
/// Triangles collide on both sides: whichever way a face was modeled, nothing goes through it.
///
/// Its queries allocate nothing: [`sphere_contacts`](Self::sphere_contacts) (where a sphere touches the world),
/// [`sweep_sphere`](Self::sweep_sphere) (the first place a moving sphere touches it) and
/// [`cast_ray`](Self::cast_ray) (where a ray meets it). A grid over X and Y lists the triangles of each cell, so
/// that a query looks at the few triangles around it.
///
/// ```
/// use fresnel_app::Turn;
/// use fresnel_assets::{CollisionMesh, CollisionTriangle};
/// use fresnel_core::math::Vec3;
/// use fresnel_physics::{PlacedMesh, StaticWorld};
///
/// // A 1 m square of felt, around its origin.
/// let square = CollisionMesh::new(
///     vec!["felt".to_owned()],
///     vec![
///         Vec3::new(-0.5, -0.5, 0.0),
///         Vec3::new(0.5, -0.5, 0.0),
///         Vec3::new(0.5, 0.5, 0.0),
///         Vec3::new(-0.5, 0.5, 0.0),
///     ],
///     vec![
///         CollisionTriangle { corners: [0, 1, 2], surface: 0 },
///         CollisionTriangle { corners: [0, 2, 3], surface: 0 },
///     ],
/// )?;
/// let mut world = StaticWorld::new();
/// world.bake([PlacedMesh { mesh: &square, position: Vec3::new(4.0, 2.0, 0.5), turn: Turn::new(0) }]);
///
/// // A ball of 2 cm dropped from 1 m above the square lands on it.
/// let hit = world
///     .sweep_sphere(Vec3::new(4.0, 2.0, 1.5), 0.02, Vec3::new(0.0, 0.0, -2.0))
///     .expect("the ball lands");
/// assert!(hit.point.distance(Vec3::new(4.0, 2.0, 0.5)) < 1e-6);
/// assert!((hit.time - 0.49).abs() < 1e-6); // after 98 cm of its 2 m
/// assert_eq!(hit.normal, Vec3::Z);
/// assert_eq!(world.surface_name(hit.surface), "felt");
/// # Ok::<(), fresnel_assets::CollisionProblem>(())
/// ```
#[derive(Debug)]
pub struct StaticWorld {
    triangles: Vec<WorldTriangle>,
    /// The names of the surfaces, by [`SurfaceId`].
    surfaces: Vec<String>,
    /// The triangles of each cell.
    grid: CellLists,
    /// The lowest and highest corner of the box around every triangle.
    bounds: (Vec3, Vec3),
}

impl Resource for StaticWorld {}

impl Default for StaticWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl StaticWorld {
    /// An empty world, where nothing collides.
    #[must_use]
    pub fn new() -> Self {
        let cells = cells_over(Vec3::ZERO, Vec3::ZERO);
        Self {
            triangles: Vec::new(),
            surfaces: Vec::new(),
            grid: CellLists::new(cells, 0, |_| unreachable!("no triangle to list")),
            bounds: (Vec3::INFINITY, Vec3::NEG_INFINITY),
        }
    }

    /// Replaces the world by `pieces`, baked in their order: the same pieces in the same order always give the
    /// same world.
    pub fn bake<'a>(&mut self, pieces: impl IntoIterator<Item = PlacedMesh<'a>>) -> BakeSummary {
        profile_scope!("physics.bake");
        let mut piece_count = 0;
        let baked = bake::bake(pieces.into_iter().inspect(|_| piece_count += 1));
        let bounds = baked.triangles.iter().map(WorldTriangle::bounds).fold(
            (Vec3::INFINITY, Vec3::NEG_INFINITY),
            |(min, max), (low, high)| (min.min(low), max.max(high)),
        );
        let cells = if baked.triangles.is_empty() {
            cells_over(Vec3::ZERO, Vec3::ZERO)
        } else {
            cells_over(bounds.0, bounds.1)
        };
        let triangles = baked.triangles;
        self.grid = CellLists::new(cells, triangles.len(), |index| {
            let (low, high) = triangles[index].bounds();
            cells.covering(ground(low), ground(high))
        });
        self.triangles = triangles;
        self.surfaces = baked.surfaces;
        self.bounds = bounds;
        BakeSummary {
            pieces: piece_count,
            triangles: self.triangles.len(),
            welded_vertices: baked.welded_vertices,
            split_edges: baked.split_edges,
            inner_faces: baked.inner_faces,
        }
    }

    /// Its triangles.
    #[must_use]
    pub fn triangle_count(&self) -> usize {
        self.triangles.len()
    }

    /// The name of `surface`, one of its surfaces: as the materials of the pieces' models name it, up to the
    /// first dot.
    ///
    /// # Panics
    ///
    /// If `surface` is not one of the world's: one from a world baked since.
    #[must_use]
    pub fn surface_name(&self, surface: SurfaceId) -> &str {
        &self.surfaces[surface.index()]
    }

    /// The names of its surfaces, by [`SurfaceId`]: those of the pieces' materials, up to the first dot.
    #[must_use]
    pub fn surface_names(&self) -> &[String] {
        &self.surfaces
    }

    /// Replaces `contacts` with every place where a sphere of radius `radius_m` centered on `center` touches the
    /// world, one per triangle it touches, in a fixed order. Reusing the same `contacts` from one call to the
    /// next allocates nothing once it has grown.
    pub fn sphere_contacts(&self, center: Vec3, radius_m: f32, contacts: &mut Vec<Contact>) {
        profile_scope!("physics.sphere_contacts");
        contacts.clear();
        self.for_each_contact(center, radius_m, |contact| contacts.push(contact));
    }

    /// Calls `visit` with each place where a sphere of radius `radius_m` centered on `center` touches the world,
    /// one per triangle it touches, in a fixed order: [`sphere_contacts`](Self::sphere_contacts) without a vector.
    pub(crate) fn for_each_contact(
        &self,
        center: Vec3,
        radius_m: f32,
        mut visit: impl FnMut(Contact),
    ) {
        let reach = Vec3::splat(radius_m);
        self.for_each_near(center - reach, center + reach, |triangle| {
            if let Some(contact) = triangle.contact(center, radius_m) {
                visit(contact);
            }
        });
    }

    /// The first place where a sphere of radius `radius_m`, moving from `center` to `center + motion`, touches
    /// the world, moving into it: nothing if it moves freely, or only along or away from what it touches.
    ///
    /// A sphere starting in contact and moving into the world hits it at once, at a time of 0. A sphere resting
    /// on the ground and rolling along it hits nothing, seams and the diagonals of quads included, whichever way
    /// the ground faces: a motion into what it touches by a rounding error, under a hundred thousandth of its
    /// length, slides along it.
    #[must_use]
    pub fn sweep_sphere(&self, center: Vec3, radius_m: f32, motion: Vec3) -> Option<SweepHit> {
        profile_scope!("physics.sweep_sphere");
        let end = center + motion;
        let reach = Vec3::splat(radius_m);
        let mut first: Option<SweepHit> = None;
        self.for_each_near(
            center.min(end) - reach,
            center.max(end) + reach,
            |triangle| {
                if let Some(hit) = triangle.sweep(center, radius_m, motion) {
                    first = Some(first.map_or(hit, |first| first.first(hit)));
                }
            },
        );
        first
    }

    /// Where `ray` first meets the world, from either side of its triangles: the ground under the cursor.
    #[must_use]
    pub fn cast_ray(&self, ray: Ray) -> Option<RayHit> {
        profile_scope!("physics.cast_ray");
        let (enter, exit) = self.ray_span(ray)?;
        let (from, to) = (ray.point_at(enter), ray.point_at(exit));
        let mut first: Option<RayHit> = None;
        self.for_each_near(from.min(to), from.max(to), |triangle| {
            if let Some(hit) = triangle.cast(ray.origin(), ray.direction())
                && first.is_none_or(|first| hit.distance_m < first.distance_m)
            {
                first = Some(hit);
            }
        });
        first
    }

    /// The distances along `ray` at which it enters and leaves the box around the world, if it crosses it ahead
    /// of its origin.
    fn ray_span(&self, ray: Ray) -> Option<(f32, f32)> {
        let (low, high) = self.bounds;
        let (origin, direction) = (ray.origin(), ray.direction());
        let mut enter = 0.0_f32;
        let mut exit = f32::INFINITY;
        for axis in 0..3 {
            if direction[axis] == 0.0 {
                if origin[axis] < low[axis] || origin[axis] > high[axis] {
                    return None;
                }
            } else {
                let to_low = (low[axis] - origin[axis]) / direction[axis];
                let to_high = (high[axis] - origin[axis]) / direction[axis];
                enter = enter.max(to_low.min(to_high));
                exit = exit.min(to_low.max(to_high));
            }
        }
        (enter <= exit).then_some((enter, exit))
    }

    /// Calls `visit` with each triangle whose box overlaps the box from `min` to `max`, once, in a fixed order.
    fn for_each_near(&self, min: Vec3, max: Vec3, mut visit: impl FnMut(&WorldTriangle)) {
        let triangles = &self.triangles;
        for_each_overlapping(
            &self.grid,
            |index| triangles[index].bounds(),
            (min, max),
            |index| visit(&triangles[index]),
        );
    }
}

/// Calls `visit` with each item of `grid` whose box, `bounds(item)`, overlaps the box `(min, max)`, once, in a
/// fixed order.
fn for_each_overlapping(
    grid: &CellLists,
    bounds: impl Fn(usize) -> (Vec3, Vec3),
    (min, max): (Vec3, Vec3),
    mut visit: impl FnMut(usize),
) {
    let cells = grid.cells();
    let rect = cells.covering(ground(min), ground(max));
    for row in rect.rows {
        for column in rect.columns.clone() {
            for &item in grid.items(column, row) {
                let item = item as usize;
                let (low, high) = bounds(item);
                if low.cmpgt(max).any() || high.cmplt(min).any() {
                    continue;
                }
                // An item is listed in every cell its box covers: it is visited in the cell holding the lowest
                // corner of the overlap of the two boxes, which both cover.
                if cells.cell_of(ground(low.max(min))) == (column, row) {
                    visit(item);
                }
            }
        }
    }
}

/// The cells of the grid over the box from `min` to `max`.
fn cells_over(min: Vec3, max: Vec3) -> Cells {
    Cells::at_most(ground(min), ground(max), CELL_SIDE_M, MAX_CELLS)
}

/// `point` seen from above: its X and Y.
fn ground(point: Vec3) -> GroundPoint {
    GroundPoint {
        x_m: point.x,
        y_m: point.y,
    }
}
