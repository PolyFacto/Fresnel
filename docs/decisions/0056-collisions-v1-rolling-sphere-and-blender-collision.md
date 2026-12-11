# 0056 — Collisions v1: a rolling sphere against the course's triangles, collision geometry from Blender

- **Status**: Accepted; the static world's bake completed by [ADR 0058](0058-static-world-bake.md) (faces pressed
  together at a seam dropped)
- **Date**: 2026-12-10

## Context
The first game is a mini golf ([ADR 0055](0055-first-game-mini-golf-in-the-dark.md)): the ball's feel is the game.
Its courses are assembled from a kit of pieces modeled in Blender, placed in a scene and turned by 90°, with ramps,
slopes, jumps and banked turns: a 3D sphere against static triangles, where the plan for crowds was ground-plane
shapes ([physics.md](../architecture/physics.md)).

The game draws pre-rendered sprites ([ADR 0004](0004-pre-rendered-2-5d-sprites.md)): it holds no 3D shape of the
course. The only place the shape exists is the Blender file the sprite is rendered from.

Constraints:
- the founder makes the art alone: every step added to making a piece costs every piece of every game;
- the editor comes after this milestone (M7): holes are assembled in scene files first;
- the same shot must give the same result on every machine and any number of threads, for replays and for tests
  that hold the ball's feel in place;
- the scale is small: a hole is tens of pieces, thousands of triangles, one moving ball;
- physics is built in-house ([ADR 0003](0003-dependency-policy.md)).

## Decision

### Collision geometry from Blender
- **What is visible collides, by default.** Two collections, named exactly, mark the exceptions:
  - **`Decor`**: rendered, not collided (grass, torches, pebbles);
  - **`Collision`**: collided, not rendered (an invisible wall, the simple stand-in for a detailed object, which
    then goes into `Decor`).

  Collections inside them count as part of them. An object in both is refused.
- **The surface is the material's name up to its first dot**: `felt`, `felt.dark` and `felt.001` (the suffix
  Blender adds to a copy) are all felt. The game lists its surfaces (felt, wood, stone, sand, ice…) and their
  values in a data file of its content. A collided face whose surface the game does not list, or without a
  material, stops the export, naming the object and the material. Objects of `Collision` need a material too.
- **The tool fixes what is not a mistake**, on its own copy (the model's file is never modified): modifiers and
  object transforms applied, the triangles' winding made consistent, degenerate triangles dropped, the model's own
  vertices welded. It warns above a triangle budget per model, set by measurement in
  [issue #115](https://github.com/PolyFacto/Fresnel/issues/115).
- **No conversion**: Blender and the engine both count in meters with Z up. The geometry is written relative to
  the model's origin, which is the sprite's anchor ([asset-pipeline.md](../asset-pipeline.md#model-conventions)).
- The collision is written next to the rendered sprite, in a format `fresnel_assets` loads (chosen in #115), and
  hot reloaded like every asset. A model with nothing collided (a torch) has no collision file.

### The static world
- **Placed pieces are baked into one set of world-space triangles** when the scene spawns, and baked again when a
  piece is moved, added, removed or reloaded. A piece names its turn, 0 to 3 quarter turns about Z: a quarter turn
  swaps and negates coordinates, exactly. Pieces are baked in the order of their stable scene numbers, so the same
  scene gives the same world.
- **Seams**: vertices of neighboring pieces closer than a tolerance are welded, and a vertex lying on a
  neighbor's edge splits that edge, so that pieces need not cut their shared edges alike. The only rule for the
  founder: pieces meet exactly, as their sprites already must.
- **No ghost bumps**: at the bake, each triangle edge is flagged active when it borders nothing or when its two
  triangles meet at more than a few degrees. A contact on an inactive edge, or on a vertex whose edges are all
  inactive, takes the triangle's normal: a rolling ball crosses seams and a quad's diagonal without a bump, and
  still pivots over a real edge (the top of a ramp).
- **Triangles collide on both sides**: the founder never has to keep faces turned outward, and the sweep below
  never lets the ball through a surface.
- **Broadphase**: a fixed 2D grid over X and Y, each cell listing the triangles whose bounds overlap it, in one
  array with the index of each cell's first entry, as `SpatialGrid` lays out its points. The geometry of the grid
  (cell of a point, cells of a box) is shared with `SpatialGrid`, not copied. Built at each bake.
- **Queries** ([issue #116](https://github.com/PolyFacto/Fresnel/issues/116)): a sphere's contacts at a place, a
  sphere swept along a move (its first hit's time, point, normal and surface), a ray. No allocation per query.

### The ball
- **A rigid sphere**: position, velocity and angular velocity. At the contact, the ball slides with the surface's
  sliding friction until its contact point stops (it rolls), then slows with the surface's rolling resistance.
  Gravity along a slope speeds a rolling ball by 5/7 of what it speeds a sliding one. Bounces use the surface's
  restitution. The player gives no spin in v1; the model would take it.
- **Fixed tick cut into substeps** (their number is tuning data, measured in
  [issue #117](https://github.com/PolyFacto/Fresnel/issues/117)). Each substep moves the ball by sweeping it: it
  stops at the first hit, responds, and goes on with the time left, a few times at most. **No tunnelling at any
  speed.**
- **Coming to rest**: slower than a threshold for a time, on a slope its rolling resistance holds, the ball
  sleeps, its velocities set to exactly zero; a force or an impulse wakes it.
- **The cup is geometry**: a hole in the felt. The ball drops in when slow and runs over it when fast, from the
  cup's shape alone. A pull towards the cup, if playtests ask for it, is a scripted force.
- **A shot is a change of velocity**, sent to the simulation as a command, so that it can be replayed.
- **Tuning as data**: the surfaces (sliding friction, rolling resistance, restitution) and the ball (radius,
  gravity, substeps, rest thresholds) in the game's content, hot reloaded, unknown fields refused.

### Determinism
Rules for the simulation's code, physics and everything feeding it:
- **`f32` with addition, subtraction, multiplication, division and square root only**: IEEE 754 rounds them
  exactly the same on every x86-64 CPU, and Rust never reorders or fuses them.
- **No standard transcendental functions** (`sin`, `cos`, `tan`, `exp`, `ln`, `powf`, `atan2`…): they come from
  each platform's C library (MSVC on Windows, glibc on Linux) and may differ in their last bit. Where one is needed
  (a turning obstacle), `fresnel_core` provides an in-house version built from the operations above. The same goes
  for `glam` functions calling them (`Quat::from_rotation_z`).
- **No `mul_add`, no approximate SIMD instructions** (reciprocal square root, reciprocal): their results differ
  between Intel and AMD, and the Steam Deck is AMD. `glam` 0.34 uses neither for its operations (checked in its
  sources).
- **No order depending on threads**: one ball simulated on one thread, sums in a fixed order, the bake in scene
  order.
- **Checked by tests**: a shot's rest point compared bit for bit with a value stored in the test, on both CI
  runners (#117).

This does not reopen [ADR 0012](0012-multiplayer-ready-architecture.md): networking stays server-authoritative,
not lockstep. Determinism here serves replays, and tuning and tests that give the same answer every time.

### Rust, data and Luau
- **Rust**: the bake, the queries, the ball's motion, its contacts, its rest.
- **Data**: surfaces and the ball's values.
- **Luau** ([ADR 0009](0009-luau-scripting.md)): the shot, added forces (the cup's pull, wind, boosters), and
  reactions to events the physics reports: a contact (its surface and impact speed, for sounds), the ball at
  rest.

### Later, without throwing v1 away
- **Capsules** (characters): the same closest-point routines along a segment instead of at a point, against the
  same static world.
- **Moving obstacles** (a windmill, gates): kinematic bodies, each its own triangles in local space with a
  transform set every tick; queries run in their space, and a contact takes the obstacle's motion into account.
  Their turning uses the deterministic functions above, on the clock their sprite's animation follows.
- **Crowds of circles** on the ground plane keep `SpatialGrid`.

## Consequences
- Most pieces need nothing beyond modeling them; the founder's rules are two collections, material names and
  pieces that meet exactly ([asset-pipeline.md](../asset-pipeline.md) documents them with #115).
- The image and the collision come from the same model: they match by construction, and exporting a piece again
  changes both.
- The asset pipeline gains a collision file per model, and the tools a dependency on the game's list of surfaces.
- The determinism rules are a discipline on all simulation code, Luau's script API included
  ([issue #113](https://github.com/PolyFacto/Fresnel/issues/113) must not hand scripts the platform's `math.sin`
  for forces).
- A sweep costs more per substep than a plain overlap test; with one ball, this is negligible.
- A 2D grid lists every level of stacked geometry (a bridge over a path) in the same cells: fine for a course, to
  be measured if a game stacks many levels.
- The physics overview's initial scope (ground-plane shapes first) changes: a 3D sphere comes first
  ([overview.md](../architecture/overview.md#physics-in-house)).

## Rejected alternatives
- **Collision taken from the sprites' depth and normals**: one view only, so the back of a wall and the underside
  of a ramp do not exist; a surface rebuilt pixel by pixel is bumpy; no surface materials.
- **Collision drawn in the editor**: the editor comes after this milestone, ramps and banked turns are poorly made
  of simple shapes, every piece would be made twice, and the image and the collision could drift apart.
- **Collision always modeled apart** (an explicit collision object per model): work on every piece for nothing in
  the common case, where the visible shape is the right one.
- **Surfaces as custom properties of materials**: hidden in Blender's interface, where material names show in
  every list; cutting at the first dot absorbs the suffixes Blender adds by itself.
- **A ball without spin** (a point slowed by rolling resistance): simpler, but no skidding after a hard shot and
  no 5/7 on slopes without faking them; the spin costs little for one ball.
- **Discrete steps** (overlap tests only, more substeps): the strongest shot could still go through a thin border.
- **Pieces required to cut shared edges alike**: a rule the founder would have to keep on every piece; splitting at
  the bake removes it.
- **One-sided triangles**: robust when a body sinks into a surface, but faces turned the wrong way would let the
  ball through; the sweep prevents sinking anyway.
- **A bounding volume hierarchy**: more code, faster only on geometry stacked over many levels.
- **Fixed-point arithmetic**: deterministic everywhere, but `glam` could not be used and every routine would be
  written by hand; the `f32` rules suffice on the x86-64 targets ([ADR 0008](0008-platforms.md)).
