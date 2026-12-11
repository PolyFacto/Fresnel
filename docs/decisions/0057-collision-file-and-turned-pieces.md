# 0057 — The collision file, and pieces turned by quarter turns

- **Status**: Accepted; `fresnel_physics` not depending on `fresnel_app` superseded by
  [ADR 0058](0058-static-world-bake.md)
- **Date**: 2026-12-10

## Context
[ADR 0056](0056-collisions-v1-rolling-sphere-and-blender-collision.md) exports each model's collision from Blender
next to its sprite and leaves two choices to [issue #115](https://github.com/PolyFacto/Fresnel/issues/115): the
format `fresnel_assets` loads, and how a scene turns a piece, 0 to 3 quarter turns, so that its sprite and its
collision turn together. The sprite already has a heading (`AnimatedSprite`'s, 0 facing +Y), and the model is built
facing −Y ([asset-pipeline.md](../asset-pipeline.md#model-conventions)): an unturned piece's sprite is its
direction facing −Y, heading 180°.

## Decision
- **A binary file per model, `collision.fcol`**, next to `sprite.ron`: a 16-byte header (`FCOL`, version, counts),
  the surfaces by name, the vertices (three `f32`), the triangles (three `u32` corners and a `u16` surface), little
  endian ([its layout](../asset-pipeline.md#the-fcol-format)). One type, `CollisionMesh` (`fresnel_assets`), writes
  and reads it, checking every index, as `GpuImage` does `.ftex` files.
- **Surfaces are stored by name**: the game's list (`content/physics/surfaces.ron`) checks the export and will
  give each surface its values, but reordering or extending it changes no collision file.
- **The processing is Rust's**: the Blender script only extracts each collided object's evaluated triangles with
  its materials into an intermediate RON file the tool consumes; welding, dropping degenerate triangles, winding
  and checking surfaces are tested Rust in `fresnel_tools`.
- **`Turn`, a component of `fresnel_app`**: 0 to 3 quarter turns counterclockwise seen from above, in scene files
  `Turn: 1`. It is the single source of the turn: the renderer shows a turned entity's animated sprite from the
  direction its front then faces (heading 180° − 90° × turns), ignoring the sprite's own heading; the physics
  turns its collision by swapping and negating coordinates, exactly. `Turn(0)` shows the piece as it was modeled.

## Consequences
- The engine reads a collision without parsing text or allocating per triangle beyond its arrays; the tool's
  tests load what it writes through the same definition.
- A Blender script stays thin: what is tested lives in Rust.
- A piece placed without `Turn` shows its sprite at its heading (0 faces +Y, its back) while its collision stays
  as modeled: pieces are always placed with a `Turn`, even 0. The mini golf demo does; the editor (M7) will.
- A sprite turned by quarter turns needs a count of directions that is a multiple of 4 (the renderer warns
  otherwise); 4 suffice for pieces, rendered in 8 until a count per sprite exists (#73).
- `fresnel_physics` depends on `fresnel_assets` (the mesh and its scene component, `StaticCollider`); it does not
  depend on `fresnel_app`, whose tests use the physics' grid.

## Rejected alternatives
- **RON for the collision**: readable, but a cup's 164 triangles already make several kilobytes of text to parse
  at each reload, and nobody edits collision by hand: Blender is its source.
- **glTF or OBJ exported by Blender**: a format meant for rendering, where the surfaces would have to travel as
  material names to resolve again, and a dependency to read it.
- **Surfaces as indices into the game's list**: shorter, but every collision file would have to be exported again
  when the list changes order.
- **The turn as the sprite's heading**: a heading is any angle, while collision turns only by quarter turns, and
  the heading counts from the sprite's back; two fields saying one thing could disagree.
- **The turn inside `StaticCollider`**: the renderer would read a physics component, or the sprite would need its
  own copy.
