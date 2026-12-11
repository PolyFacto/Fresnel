# 0058 — The static world's bake: faces pressed together dropped, the physics on top of the app

- **Status**: Accepted
- **Date**: 2026-12-11

## Context
[Issue #116](https://github.com/PolyFacto/Fresnel/issues/116) builds the static world of
[ADR 0056](0056-collisions-v1-rolling-sphere-and-blender-collision.md): the placed pieces baked into one set of
triangles, welded across seams, their edges split where a neighbor's vertex lies on them, an edge inactive when its
two triangles meet at a few degrees or less. Two things the ADRs did not foresee showed up while building it.

**Pieces are solids.** Every piece of the test kit is a closed shape: a stone base with felt on top, wooden rails.
Where two pieces meet, the end of one base and the end of the other lie in the same plane, turned opposite ways,
and so do the ends of their rails. Measured on the test hole, the felt's edge along every seam is then shared by
four triangles (the felt of each piece and the end of each base), not two: the rule "inactive when two triangles
meet at a few degrees" cannot apply, the edge stays active, and a ball rolling across the seam feels it. The ends
also hold contacts of their own along the seam, whose normals lean back towards the piece they belong to: a bump
at every seam, the one thing the static world exists to prevent. Asking the founder to model open pieces (no end
faces where a piece meets another) would be a rule on every piece of every game, and an open base renders badly.

**The bake reads the app's components.** [ADR 0057](0057-collision-file-and-turned-pieces.md) put `Turn` in
`fresnel_app` and kept `fresnel_physics` from depending on it, because `fresnel_app`'s stress scene uses the
physics' grid. But the system baking the static world reads each piece's `Position` and `Turn`, and the ball of
[#117](https://github.com/PolyFacto/Fresnel/issues/117) will move its `Position`: without the app's components,
every game would write the bake's system itself.

## Decision
- **Faces pressed together are dropped at the bake.** A face covered whole (to 0.1 % of its area, for rounding) by
  faces of the same plane, within the weld tolerance, turned the other way is inside the course: it is left out of
  the static world. Only faces with an edge shared by more than two triangles are looked at: elsewhere, a face
  inside changes nothing to what a ball feels, and the search stays cheap. The cover is exact, not sampled: each
  facing triangle clips the face (Sutherland and Hodgman), and their common areas are summed, however each side
  was cut into triangles.
- A face covered in part (a tall piece beside a low one) stays: the part not covered is a real wall.
- **`fresnel_physics` depends on `fresnel_app`.** `fresnel_physics::add_static_world(&mut app)` adds the
  `StaticWorld` resource and a simulation system baking it whenever a piece (an entity with a `StaticCollider` and
  a `Position`, turned by its `Turn`) is spawned, moved, turned, despawned, or its mesh loaded or reloaded. The
  app's examples, benchmarks and integration tests keep using the physics' grid through a dev-dependency, which
  Cargo allows; the app's unit tests must not, or they would see two copies of the app's types.
- **The bake follows the scenes' order**: pieces in the order of their scenes, then of their numbers in each file
  (`SceneSpawner::spawned`), then those spawned otherwise in the order of the query, so that a scene reloaded gives
  the world it gives when loaded first.

## Consequences
- The founder's only rule stays the one of ADR 0056: pieces meet exactly. Closed pieces, the natural way to model
  them, cross seams without a bump.
- On the test hole, 149 of 640 triangles are left out of the bake as faces inside; the baked world is smaller.
- The bake takes 1 ms for the test hole and 44 ms for a field of 256 pieces (a full course and more): once when a
  level spawns, and again when a piece changes (hot reload, the editor of M7), where a hole bakes in a millisecond.
- A face inside without an edge shared by more than two triangles stays in the world. It changes no contact on the
  course's surfaces: a ball never reaches it.
- `fresnel_physics` now sits above `fresnel_app`, as `fresnel_input` and `fresnel_render` do; this supersedes ADR
  0057's consequence that it does not depend on it.

## Rejected alternatives
- **Open pieces, modeled without their ends**: a rule on every piece, and a base open at its ends shows its inside
  in the sprites at some angles.
- **Rules for edges of more than two triangles** (inactive when two of them continue each other flat): the ends'
  own contacts along the seam would remain, their normals leaning back: the bump would only move.
- **Dropping only identical triangles turned opposite ways**: the two ends of a seam are often cut along different
  diagonals (measured: only 25 such pairs on the test hole, of 149 faces inside).
- **Sampling a face at a few points to tell whether it is covered**: cheaper to write, but a hole between the
  samples would go unseen; the exact clipping costs little once the search is limited to crowded edges.
- **A bake function only, its system written by each game**: the same system copied into every game, and the
  scene order easy to get wrong.
