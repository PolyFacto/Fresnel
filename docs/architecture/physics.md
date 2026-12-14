# Physics

> Living document. Implemented in `fresnel_physics`, following [ADR 0021](../decisions/0021-physics-crate-and-parallel-spatial-grid.md).
> The broadphase of crowds ([issue #27](https://github.com/PolyFacto/Fresnel/issues/27)), and collisions v1, built
> with milestone M6, designed in [ADR 0056](../decisions/0056-collisions-v1-rolling-sphere-and-blender-collision.md)
> ([below](#collisions-v1)): the static world and its queries
> ([ADR 0058](../decisions/0058-static-world-bake.md)), and the rolling ball.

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
  a row of cells is one slice. The cells' geometry (the cell of a point, the cells of a rectangle) is shared with
  the static world's grid.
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

Designed in [ADR 0056](../decisions/0056-collisions-v1-rolling-sphere-and-blender-collision.md) for the first game,
a mini golf ([ADR 0055](../decisions/0055-first-game-mini-golf-in-the-dark.md)): a rolling ball (a sphere) against
the course's static triangles, exported from Blender. Built in three steps:

| Step | Issue | Delivers |
|---|---|---|
| Collision geometry (done) | [#115](https://github.com/PolyFacto/Fresnel/issues/115) | Each model's collision exported from Blender next to its sprite, loaded and hot reloaded; a mini golf test kit |
| Static world and queries (done) | [#116](https://github.com/PolyFacto/Fresnel/issues/116) | Placed pieces baked into one set of triangles; sphere contacts, swept sphere, ray |
| Rolling ball (done) | [#117](https://github.com/PolyFacto/Fresnel/issues/117) | The ball's motion, surfaces, rest, the cup; tuning as data |

- **From Blender**: what is visible collides; the `Decor` collection is rendered and not collided, the
  `Collision` collection collided and not rendered. A face's surface is its material's name up to the first dot
  (`felt.dark` is felt), among the surfaces the game lists. Exported by `fresnel_tools render` next to the sprite
  as `collision.fcol`, loaded as a `CollisionMesh` asset ([asset-pipeline.md](../asset-pipeline.md#collision),
  [assets.md](assets.md#collision)).
- **Placed pieces**: an entity with a `StaticCollider` (its model's `CollisionMesh`), a `Position` and a `Turn`
  (0 to 3 quarter turns counterclockwise, `fresnel_app`, which turns its sprite too,
  [ADR 0057](../decisions/0057-collision-file-and-turned-pieces.md)).
- **The ball** ([below](#the-ball)): a rigid sphere (velocity and angular velocity) that slides then rolls, with
  the surface's sliding friction, rolling resistance and restitution; moved by sweeping at each substep of the
  tick, so that it never goes through a surface; asleep, its velocities exactly zero, when at rest. The cup is
  geometry.
- **Rust, data, Luau**: the physics in Rust; surfaces and the ball's values as hot-reloaded data; the shot, added
  forces and reactions to contacts in Luau.

### The static world

`fresnel_physics::add_static_world(&mut app)` adds a `StaticWorld` resource, baked at the start of a tick (stage and
system `physics.static_world`, the bake itself in the zone `physics.bake`) whenever a piece was spawned, moved,
turned, despawned, or its mesh loaded or reloaded. It
also loads and reloads the collision meshes once per frame (`physics.collision_meshes`, which
`fresnel_physics::add_collision_meshes` adds alone to an app that draws the collision without simulating it: the
editor), and registers the scene components the bake reads (`StaticCollider`, `Position`, `Turn`). A game calls it
before adding its own simulation stages, which then query the world baked from the tick's pieces.

`PlacedMesh::triangles` gives a placed piece's triangles in the world with their surfaces' names: what the bake welds,
and what the editor's collision overlay and the kit demo's collision view draw, each surface in the debug color its
name picks (`Color::of_name`, `fresnel_render`) ([ADR 0070](../decisions/0070-editor-overlays.md)).

```rust
let mut app = App::new(AppSettings::new(seed));
fresnel_physics::add_static_world(&mut app);
// In a system of the simulation:
fn roll(world: Res<StaticWorld>, mut balls: Query<&mut Ball>) {
    for mut ball in balls.iter_mut() {
        if let Some(hit) = world.sweep_sphere(ball.center, ball.radius_m, ball.motion) {
            // hit.time, hit.point, hit.normal, world.surface_name(hit.surface)
        }
    }
}
```

| Query | Gives |
|---|---|
| `sphere_contacts(center, radius_m, &mut contacts)` | Every triangle a sphere touches: point, normal (from the triangle towards the sphere), depth, surface |
| `sweep_sphere(center, radius_m, motion)` | The first place a sphere moving by `motion` touches the world, moving into it: time (0 to 1 of the motion), point, normal, surface |
| `cast_ray(ray)` | Where a ray first meets the world: distance, point, normal turned towards the ray's origin, surface (the ground under the cursor) |

- **No allocation per query**: the contacts go into a vector the caller keeps from one call to the next.
- **Both sides collide**: whichever way a face was modeled, nothing goes through it.
- **A sweep reports only what the sphere moves into**: a ball resting on the felt and rolling along it hits
  nothing; touching a triangle and moving into it, it hits it at time 0.
- **A touching sphere slides within rounding**: at time 0, a motion into the triangle by less than a hundred
  thousandth of its length (`SLIDE_APPROACH`) is a motion along it, and hits nothing. On a surface off the world's
  axes, a velocity along it rounds into it as often as away from it (two parts in ten million at most, measured
  over the tests' shots): hit after hit at time 0, the ball would stand still while keeping its speed. The price:
  a ball could sink into a wall it grazes under that angle by 10 µm per meter slid at most.
- **Surfaces** are named as the models' materials name them (`world.surface_name(hit.surface)`,
  `world.surface_names()`); the game's surfaces file gives them their values ([the ball](#the-ball)).
- `StaticWorld::bake(pieces)` bakes pieces given directly, without the ECS (tests, benchmarks, tools). It returns
  what it did: pieces, triangles, vertices welded, edges split, faces inside left out (logged by the system:
  `` static world baked: 10 pieces, 491 triangles, 90 vertices welded, 12 edges split, 149 faces inside left out ``).

### How the bake works

1. **Placing**: each piece's vertices turned by its `Turn` (coordinates swapped and negated, exactly), then moved
   by its `Position`. Pieces in the order of their scenes and their numbers in them (`SceneSpawner::spawned`), then
   those spawned otherwise in the query's order: the same level always gives the same world, reloaded or not.
2. **Welding**: vertices closer than 0.5 mm become the first of them (looked up by cubes of that side). Pieces
   meeting exactly, as their sprites must, then share their seam's vertices.
3. **Splitting**: a vertex lying on another triangle's edge, inside its ends (within the weld tolerance), splits
   that triangle in two from the vertex to the opposite corner, keeping its winding: pieces need not cut their
   shared edges alike.
4. **Faces inside** ([ADR 0058](../decisions/0058-static-world-bake.md)): pieces are solids, so where two meet, the
   end of one lies against the end of the other, turned the other way. A face with an edge shared by more than two
   triangles, covered whole by faces of its plane turned the other way (their common areas found by clipping), is
   left out. Otherwise the felt's edge along each seam would border four triangles and stay active: a bump at every
   seam.
5. **Active edges**: an edge is inactive when exactly two triangles share it and their normals differ by 1° or
   less (after turning one over if the two are wound apart); a corner is inactive when all its edges are. Measured
   on the test hole: seams and quads' diagonals meet at 0.03° at most, the slope's foot and top at 5.7°, the
   kicker at 7.6°, the cup's wall at 11.25°. A contact on an inactive edge or corner takes the triangle's normal:
   a ball crosses a seam or a diagonal without a bump, and still pivots over the top of a ramp, where the contact's
   normal turns from one face's to the other's.
6. **Grid**: cells of 0.25 m over X and Y (larger if a level is so spread out that it would need more than a
   million), each listing the triangles whose box overlaps it, laid out as `SpatialGrid`'s points. A query visits
   the cells of its box, and each triangle once: in the cell holding the lowest corner of the overlap of the two
   boxes.

### Performance

`cargo bench -p fresnel_physics --bench static_world`, on the test kit's pieces. Intel Core i9-9900K, Windows 11,
December 2026.

| Measure | Time |
|---|---|
| Bake: the test hole (10 pieces, 491 triangles) | 0.92 ms |
| Bake: a field of 16 × 16 pieces (a full course and more: 20,252 triangles placed, 13,061 baked) | 44 ms |
| `sweep_sphere`: a ball moving 2 cm (a substep of a fast shot) | 0.28 µs |
| `sphere_contacts` | 0.20 µs |
| `cast_ray`: a camera's ray at 40° | 2.2 µs |

The queries are measured at 1,000 places picked at random over the field. A ball takes a few sweeps per substep:
the queries cost nothing next to a tick. The bake runs when a level spawns and when a piece changes; most of its
time goes to finding faces inside and splitting edges.

### Tests

- Geometry (`static_world/geometry.rs`): closest points on each feature, a sphere meeting a face from either side,
  an edge inside its ends, a corner, and at once when rounding leaves it a hair inside them; a line crossing a
  triangle.
- Bake: active edges (a flat diagonal, a fold, a triangle turned over, a vertex among flat edges), faces inside
  (pressed together however cut, turned alike or apart, covered in part), the cells of the grids.
- Integration (`tests/static_world`), on the test kit's files as Blender exported them (`tests/kit`): a ball
  dropped onto every piece's lane, turned every way, lands on its felt; beside a piece it falls past; the rails
  stop it, the closing rail where its piece is turned, the post, the cup's bottom; rolling across seams and
  diagonals, resting or a little sunk, it hits nothing, and every contact there is straight up; over the crest of
  a hump the contact's normal turns through straight up; pressed onto the hump step by step as a shot's substeps
  press it, sliding along the felt, it never sinks into it nor meets a wall there; a ray finds the felt under a camera, and triangles from
  below; a headless app bakes its world again when a piece is turned, moved or despawned.
- Demo: `examples/minigolf_kit` (`fresnel_platform`): the hole's collision drawn over its sprites, colored by
  surface, and the ball ([below](#the-ball)) aimed with the mouse or a gamepad ([input.md](input.md#aiming)).

### The ball

`fresnel_physics::add_balls(&mut app, &settings, &surfaces)` moves every entity with a `Ball` and a `Position` (its
center) at each tick of the simulation, on the static world (which it adds first), with a `BallTuning` read from
two data files of the game's content. A game calls it before adding its own simulation stages: they see the balls
moved in their tick, and the tick's `BallEvents`; their shots and pushes move the balls from the next tick.

```rust
fresnel_physics::add_balls(
    &mut app,
    &VirtualPath::new("physics/ball.ron")?,
    &VirtualPath::new("physics/surfaces.ron")?,
);
app.world_mut().spawn((Ball::new(), Position::new(tee)));
// In a system of the game's simulation:
fn play(events: Res<BallEvents>, mut balls: Query<&mut Ball>) {
    for ball in balls.iter_mut() {
        if ball.is_at_rest() { ball.shoot(Vec3::new(0.0, 2.0, 0.0)); } // a command of the player
        ball.add_acceleration(Vec3::new(0.3, 0.0, 0.0));               // wind, for the next tick
    }
    for (entity, event) in events.current() { /* BallEvent::Shot, Contact { surface, impact_speed_m_per_s }, Rest */ }
}
```

A ball's events in a tick, in order: `Shot` first when it was shot since the previous tick, then its `Contact`s, then
`Rest`. `BallEvents` and `TriggerEvents` are tick events ([app.md](app.md#tick-events)): the simulation reads the
running tick's (`current()`), the presentation those of every tick since the previous frame (`of_frame()`), each
once: the sounds of every impact ([audio.md](audio.md#sounds-in-the-world)). Scripts handle them as `ball_shot`,
`ball_contact` and `ball_rest` ([scripting.md](scripting.md#events)), and see `Ball` ([ADR 0060](../decisions/0060-script-api.md)).

#### Trigger zones

An entity with a `Trigger { size_m }` and a `Position` is a box of the world, its edges along the axes, centered on
the position: at each tick, after the balls move, the stage `physics.triggers` reports each ball whose center
entered or left it in the `TriggerEvents` resource, sorted by zone, then ball, entering before leaving. A ball
despawned inside a zone leaves it. Zones stop nothing; every ball is tested against every zone, few of both in a
game of balls. Scene files write them `Trigger: (size_m: (0.5, 0.5, 0.4))`; scripts handle `trigger_entered` and
`trigger_left`, targeting the zone, and read or write `Trigger[zone].size_m`.

| `Ball` | Does |
|---|---|
| `Ball::new()` | A still ball, awake: placed, it settles where it stands, then comes to rest |
| `shoot(velocity_change)` | Changes its velocity, in m/s, without spin, as a putter does; wakes it |
| `set_velocity(velocity)` | Gives it that velocity, in m/s, without spin, unreported: `Vec3::ZERO` stops it where it stands, to settle and rest there, as a rule putting a ball back does after moving it; wakes it |
| `add_acceleration(acceleration)` | Pushes it during the next tick, in m/s², a force per unit of mass (a cup's pull, wind, a booster); wakes it if its surface does not hold it against the push |
| `velocity()`, `angular_velocity()`, `is_at_rest()` | Its state, for scripts and the presentation; its center is its `Position`, drawn interpolated between ticks |
| `ground()` | The surface it rolls or rests on, `None` in the air (scripts: `Ball.ground`, the surface's name): the sound of its roll |
| `advance(&mut center, &world, &tuning, step_secs, &mut on_event)` | Moves it for one tick without the ECS: tests, and the presentation predicting a shot's path with the simulation's own code |

**Motion**, at each substep of the tick (`ball/substep.rs`, `ball/rigid.rs`):

1. **Support**: of the surfaces the ball touches or nearly (within half a millimeter), the one gravity and the pushes
   press it hardest on, unless it leaves it faster than a bounce.
2. **Forces**: gravity and the tick's pushes change its velocity.
3. **Friction**, on its support: the contact point slips while the ball skids; an impulse against the slip, at most
   the surface's sliding friction times the press, slows the ball and turns it. Cancelling the slip takes 2/7 of
   it (a solid sphere's moment of inertia is 2/5 of its mass times its radius squared): a ball shot without spin
   rolls at 5/7 of its speed, and gravity down a slope speeds a rolling ball by 5/7 of what it speeds a skidding
   one, from the model alone.
4. **Rolling resistance**, once it rolls: a force at its center, the surface's rolling resistance times the press,
   against its motion; a rolling ball takes 5/7 of it in speed, its turning slowing with it. A slope steeper than
   the coefficient (rise over run) keeps a ball rolling down; a gentler one holds it.
5. **Move**: swept against the static world. At the first hit, the ball bounces if it moves into the surface faster
   than `min_bounce_speed_m_per_s` (not counting what the substep's own gravity gave it, so that a resting ball
   never hops, whatever the number of substeps): it keeps the surface's restitution of that speed, and the
   surface's friction spins it (a ball rolling into a rail hops a little); a `Contact` event reports it. Slower, it
   slides along the surface. It then moves on for the time left, 4 hits at most: it never goes through a surface.
   Sliding, it hits that surface no more ([the static world](#the-static-world) lets a touching sphere slide
   within rounding): on a slope as on the flat, every substep moves it by what its velocity gives.

**Rest**: slower than `rest_speed_m_per_s` for `rest_secs`, on a support whose rolling resistance holds it against
gravity and the pushes, the ball sleeps, its velocities set to exactly zero, with a `Rest` event; asleep, it costs
nothing and never moves. A shot wakes it; a push wakes it only if its surface does not hold it against it.

**The cup** is a hole in the felt: a slow ball drops in, a fast one runs over it, from the cup's shape alone. On the
test kit's cup, shot from 20 cm before it: at 0.6 and 1 m/s it drops in, at 2.5 and 3.5 m/s it runs over.

**Tuning** (`BallTuning`, a resource, readable by the presentation), from two RON files of the game's content,
loaded and reloaded once per frame; balls wait where they are until both are loaded. Unknown fields and values out
of range are refused, the file named, and the previous values kept.

**The start of a level**: balls also wait while the collision mesh of any `StaticCollider` is still loading
(`BallTuning::is_ready`). A ball spawned at rest on a piece, in the same frame as the piece, stays where it was put,
however long the level takes to load: the start of a level is reproducible. Without the wait, the world held no
triangle for the ticks the load took, the ball fell, and rested inside the felt (#230). A mesh that failed to load
(its error logged) holds no ball back: its piece is left out of the world. Pieces spawned while a game runs (the
next hole) hold every ball for the frames their collision takes to load.

- `physics/ball.ron` (`BallSettings`):

  ```ron
  Ball(
      radius_m: 0.02135,             // a ball of the rules, 42.7 mm across
      gravity_m_per_s2: 9.81,
      substeps: 4,                   // steps per tick (1/60 s)
      min_bounce_speed_m_per_s: 0.15,
      rest_speed_m_per_s: 0.02,
      rest_secs: 0.25,
  )
  ```

- `physics/surfaces.ron` (`fresnel_assets::Surfaces`, the list the tools check exported models against): each
  surface's coefficients, without unit ([asset-pipeline.md](../asset-pipeline.md#collision)). A surface of the
  static world the game does not list rolls like the first it lists, with an error logged.

**Substeps**, measured ([`tests/ball`](#tests-1), with the tests' tuning, December 2026): how far a ball shot on
flat felt stops from where physics says.

| Substeps | 1 m/s (0.64 m) | 2 m/s (2.57 m) | 3.5 m/s (7.88 m) | A tick (benchmark below) |
|---|---|---|---|---|
| 1 | −18 mm | −32 mm | −45 mm | 0.56 µs |
| 2 | −8 mm | −12 mm | −31 mm | 0.96 µs |
| 4 | −3 mm | −8 mm | −13 mm | 1.8 µs |
| 8 | −2 mm | −3 mm | −4 mm | 3.7 µs |

4 is the default: within 0.4 %, at 1.8 µs a tick, nothing next to a 16.7 ms frame. A path with bounces (the test
hole's strong shot at 3.5 m/s: the hump, the kicker, the turn's rails) is more sensitive: the rest point moves by
2 cm with the number of substeps, as a real ball's would with a hair more speed. A given number always gives the
same point.

#### Performance

`cargo bench -p fresnel_physics --bench ball`: a tick of a ball rolling at 3.5 m/s on the test hole. Intel Core
i9-9900K, Windows 11, December 2026.

| Measure | Time |
|---|---|
| A tick, 1 / 2 / 4 / 8 substeps | 0.56 / 0.96 / 1.8 / 3.7 µs |
| A tick of a ball at rest | 21 ns |

#### Tests

- Unit (`ball/rigid.rs`, `ball/settings.rs`): friction turns a skid into a roll at 5/7 of the speed, or only slows
  it when weak; rolling resistance keeps the ball rolling to a stop; a bounce keeps its restitution; the settings
  refuse unknown fields, no substep and values out of range.
- Integration (`tests/ball`, with the tests' own `ball.ron` and `surfaces.ron` in `tests/ball/content`): on flat
  felt a ball stops within 1 % of the distance its friction and rolling resistance give; a hard shot skids for the
  time sliding friction gives, then rolls at 5/7 of its speed; on ice it keeps its speed; off a frictionless rail it
  bounces at the angle its restitution gives, with one contact event; at rest it never moves again, bit for bit; a
  slope gentler than the rolling resistance holds it, a steeper one rolls it down at the acceleration physics gives;
  down slopes made in code (rises of 0.1 to 0.37, with 1, 4 and 8 substeps) and down the kit's slope piece, it
  covers at every tick what its speed gives, and its energy at the foot is within 2 % of physics; it slides along
  frictionless rails off the axes without slowing nor leaving them; the strong shot on the test hole covers at
  every tick without a bounce what its speed gives, over the hump, the kicker and the turn;
  the cup takes slow balls and lets fast ones run over; 20 m/s into a rail never goes through it; a strong
  shot (3.5 m/s) on the test hole rests at a point stored bit for bit, compared on both CI runners (Windows and Linux) and
  in debug and release; a headless app loads the files, rests the ball, and rolls it when shot, through a trigger
  zone it enters then leaves, its first event `Shot`; a ball spawned at rest on a piece whose collision loads from
  its file, 0, 1 or 30 ticks later, rests where it was put, with no contact.
- Demo: `examples/minigolf_kit`: the ball shot along the hole, its path predicted by `Ball::advance` (P), a shot
  replayed from its command (R) coming to rest at the same point, bit for bit; the tuning files reloaded while it
  runs; the cup's trigger zone lighting the torches through a script.
- Demo: `examples/minigolf_hole`: one hole in the dark played from the tee to the cup, its rules in Luau, a ball
  leaving the course put back where it was shot from (`Ball.set_velocity`).

### Determinism rules

The ball must stop at the same point, bit for bit, on every machine. Simulation code, physics and everything
feeding it:

- computes in `f32` with `+`, `−`, `×`, `÷` and `sqrt` only, which IEEE 754 rounds the same on every x86-64 CPU,
  besides operations that do not round (comparisons, `min` and `max`, `floor`, conversions to integers);
- never calls the standard library's transcendental functions (`sin`, `cos`, `exp`, `powf`, `atan2`…), nor `glam`
  functions built on them (`Quat::from_rotation_z`): they come from each platform's C library and may differ in
  the last bit; `fresnel_core::math::deterministic` provides `f64` versions (fdlibm's algorithms), which scripts'
  `math` uses;
- never uses `mul_add` or approximate SIMD instructions (reciprocal square root), which differ between Intel and
  AMD; `glam` 0.34 uses neither;
- never lets the threads decide an order: sums in a fixed order, the static world baked in scene order; a hash map
  is only looked up, never iterated.

The static world and the ball follow them, and their modules' documentation (`fresnel_physics::static_world`,
`fresnel_physics::ball`) repeats them.

## Not covered yet

- Shapes for characters and crowds (circles, capsules, boxes) with height, entity handles in the grid, separation
  and sliding: with the game that needs them. Capsules will reuse collisions v1's triangle routines.
- Moving obstacles (a windmill, gates): kinematic triangle sets with a transform per tick, after collisions v1.
- Spin given by the player (a chip, a draw): the ball's model takes it, a shot gives none in v1.
- Grids whose cells hold very different numbers of points (a crowd in one corner of a large map): the bands
  are equal in rows, not in points, so one band can hold most of the work. To measure with a real level first.
