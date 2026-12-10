# Physics

> Living document. Implemented in `fresnel_physics`, following [ADR 0021](../decisions/0021-physics-crate-and-parallel-spatial-grid.md).
> For now the broadphase only ([issue #27](https://github.com/PolyFacto/Fresnel/issues/27)); collisions v1 come
> with milestone M6, designed in [ADR 0056](../decisions/0056-collisions-v1-rolling-sphere-and-blender-collision.md)
> ([below](#collisions-v1)).

## Goals

- Find the neighbours of thousands of moving entities every tick, on every core.
- Same result on any number of threads, for multiplayer and replays ([ADR 0012](../decisions/0012-multiplayer-ready-architecture.md)),
  and on every machine for the ball ([determinism rules](#determinism-rules)).
- No allocation per tick.

## Spatial grid

A `SpatialGrid` covers a rectangle of the ground plane (X, Y) cut into square cells, and holds points
(`GroundPoint`, in meters). Points outside the rectangle go to the nearest cell: nothing is lost, the border
cells only get busier.

| Operation | Does |
|---|---|
| `SpatialGrid::new(min, max, cell_side_m)` | An empty grid covering `min` to `max` |
| `grid.rebuild(&jobs, &points)` | Replaces every point, in parallel; the points of a cell keep their order in `points` |
| `grid.runs_near(center, radius_m)` | The points that may be within `radius_m` of `center`: one slice per row of cells. Every point closer than the radius is in it; farther ones are filtered by the caller |

```rust
// In a system: gather the positions in parallel, then rebuild.
fn bucket(enemies: Query<&Position>, mut grid: ResMut<EnemyGrid>, jobs: &JobSystem) {
    let EnemyGrid { positions, grid } = &mut *grid;
    enemies.par_map_into(jobs, BATCH_LEN, positions, |position| position.ground());
    grid.rebuild(jobs, positions);
}

// Then, for each enemy: its neighbours closer than the radius.
for run in grid.runs_near(position, RADIUS_M) {
    for other in run { /* distance check, then push away */ }
}
```

- **Cell side**: the distance searched for. `runs_near` then reads 3 runs of 3 cells.
- **Order**: the grid depends only on the slice it is given. Gathered with `par_map_into`, that is the query's
  order, which the ECS keeps the same for the same sequence of spawns and despawns.

## How it works

- **Layout**: every point in one array, grouped by cell (cells in row-major order), and the index of each cell's
  first point in another, plus a last entry holding the number of points. The cells of a row are consecutive, so
  a row of cells is one slice.
- **Rebuild**: two passes, each a stable counting sort run in parallel with `JobSystem::parallel_for_split`.
  1. **Stage** (`physics.grid_stage`): the points are cut into chunks of 2,048. Each chunk sorts its points by
     band (a power of two of whole rows of cells, at least 32 bands when the grid has the rows) into its own part
     of a staging buffer, and records where each band starts in it.
  2. **Sort** (`physics.grid_sort`): the start of each band in the result is the sum of its sizes in every chunk.
     Each band then reads its runs from every chunk, in chunk order, and sorts them by cell into its own range of
     the result and of the cell starts.
- **Determinism**: both sorts are stable and chunks are read in order, so each cell lists its points in input
  order. Jobs write disjoint chunks and bands: no locks, no atomics, no `unsafe` (the crate forbids it).
- **Memory**: besides the result (12 bytes per point: the point and its share of the cell starts), a staging
  buffer of 12 bytes per point and a few counters per chunk and band, all kept between rebuilds.

## Performance

`cargo bench -p fresnel_physics --bench spatial_grid`: random points at one per square meter in 1 m cells, as in
the stress scene. Intel Core i9-9900K (8 cores, 16 threads), Windows 11, December 2026.

| Points | 1 worker | 16 workers |
|---|---|---|
| 10,000 | 119 µs | 96 µs |
| 100,000 | 1.18 ms | 243 µs |

The benchmark calls `rebuild` from the main thread, which hands each pass to the pool and waits for it: at 10,000
points that hand-off is most of the cost. Called from a system (on a worker), as in the stress scene, the gather
and both passes take 88 µs at 10,000 enemies and 301 µs at 100,000 on 16 workers (`spatial.bucket` in
[performance.md](../performance.md)).

## Collisions v1

Being built. Designed in [ADR 0056](../decisions/0056-collisions-v1-rolling-sphere-and-blender-collision.md) for the first game,
a mini golf ([ADR 0055](../decisions/0055-first-game-mini-golf-in-the-dark.md)): a rolling ball (a sphere) against
the course's static triangles, exported from Blender. Built in three steps:

| Step | Issue | Delivers |
|---|---|---|
| Collision geometry (done) | [#115](https://github.com/PolyFacto/Fresnel/issues/115) | Each model's collision exported from Blender next to its sprite, loaded and hot reloaded; a mini golf test kit |
| Static world and queries | [#116](https://github.com/PolyFacto/Fresnel/issues/116) | Placed pieces baked into one set of triangles; sphere contacts, swept sphere, ray |
| Rolling ball | [#117](https://github.com/PolyFacto/Fresnel/issues/117) | The ball's motion, surfaces, rest, the cup; tuning as data |

- **From Blender**: what is visible collides; the `Decor` collection is rendered and not collided, the
  `Collision` collection collided and not rendered. A face's surface is its material's name up to the first dot
  (`felt.dark` is felt), among the surfaces the game lists. Exported by `fresnel_tools render` next to the sprite
  as `collision.fcol`, loaded as a `CollisionMesh` asset ([asset-pipeline.md](../asset-pipeline.md#collision),
  [assets.md](assets.md#collision)).
- **Placed pieces**: an entity with a `StaticCollider` (its model's `CollisionMesh`), a `Position` and a `Turn`
  (0 to 3 quarter turns counterclockwise, `fresnel_app`, which turns its sprite too,
  [ADR 0057](../decisions/0057-collision-file-and-turned-pieces.md)). The mini golf kit demo draws every piece's
  collision over its sprite, colored by surface (`examples/minigolf_kit`).
- **Static world**: placed pieces (position, 0 to 3 quarter turns) baked into one set of world-space triangles,
  welded across seams, edges split where a neighbor's vertex lies on them. Edges between triangles meeting at a
  few degrees or less are inactive: a contact there takes the triangle's normal, so seams cause no bump. Triangles
  collide on both sides. A fixed 2D grid lists each cell's triangles, sharing its cell geometry with
  `SpatialGrid`.
- **The ball**: a rigid sphere (velocity and angular velocity) that slides then rolls, with the surface's sliding
  friction, rolling resistance and restitution; moved by sweeping at each substep of the tick, so that it never
  goes through a surface; asleep, its velocities exactly zero, when at rest. The cup is geometry.
- **Rust, data, Luau**: the physics in Rust; surfaces and the ball's values as hot-reloaded data; the shot, added
  forces and reactions to contacts in Luau.

### Determinism rules

The ball must stop at the same point, bit for bit, on every machine. Simulation code, physics and everything
feeding it:

- computes in `f32` with `+`, `−`, `×`, `÷` and `sqrt` only, which IEEE 754 rounds the same on every x86-64 CPU;
- never calls the standard library's transcendental functions (`sin`, `cos`, `exp`, `powf`, `atan2`…), nor `glam`
  functions built on them (`Quat::from_rotation_z`): they come from each platform's C library and may differ in
  the last bit; `fresnel_core` provides deterministic versions where needed;
- never uses `mul_add` or approximate SIMD instructions (reciprocal square root), which differ between Intel and
  AMD; `glam` 0.34 uses neither;
- never lets the threads decide an order: sums in a fixed order, the static world baked in scene order.

## Not covered yet

- Shapes for characters and crowds (circles, capsules, boxes) with height, entity handles in the grid, separation
  and sliding: with the game that needs them. Capsules will reuse collisions v1's triangle routines.
- Moving obstacles (a windmill, gates): kinematic triangle sets with a transform per tick, after collisions v1.
- Grids whose cells hold very different numbers of points (a crowd in one corner of a large map): the bands
  are equal in rows, not in points, so one band can hold most of the work. To measure with a real level first.
