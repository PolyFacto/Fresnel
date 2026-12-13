# 0070 — Editor overlays drawn by the editor over the picture; surface colors from their names

- **Status**: Accepted; the grid's drawing superseded by [ADR 0077](0077-editor-grid-drawn-by-the-renderer.md)
- **Date**: 2026-12-12

## Context
The editor's overlays ([issue #143](https://github.com/PolyFacto/Fresnel/issues/143)) show what a scene holds beyond
its picture: the static world's collision, the trigger zones, the point lights' reaches, the grid. They show for the
whole scene, the selection's brighter, and while the game plays ([ADR 0068](0068-play-mode-in-an-app-of-its-own.md)),
so that the ball is seen against what it collides with. The kit demo already drew the collision, with the renderer's
`DebugLines` and a table of colors for the surfaces it knew (felt, wood, stone), which the issue asked to share.

Two questions:

- **Where the overlays are drawn.** `DebugLines` is a resource of the world the renderer draws, in world space, one
  pixel wide. While playing, the world drawn is the game's, in an app the editor sets aside its own from: the game
  may fill and clear its own `DebugLines` every frame (the kit demo does). The gizmos, by contrast, are painted by the
  editor with egui over the scene's image, in points.
- **What color a surface gets.** Surfaces are named by the game's Blender files; the engine knows no names.

## Decision
- **Overlays are painted by the editor over the scene's image**, in points, as the gizmos are
  (`scene_view/overlays.rs`), from the components of the world shown: the edited world, or the game's while it
  plays, read and never written. The trigger zones' boxes and the lights' reaches are laid out by the same code as
  their gizmos (`lay_out_box`, `lay_out_reach`), without handles; unselected things are faint. While editing, the
  selection's zones and lights are left to their gizmos.
- **The collision's geometry is shared through `fresnel_physics`**: `PlacedMesh::triangles` gives a placed piece's
  triangles in the world with their surfaces' names; the bake, the editor's overlay and the kit demo's collision view
  all use it. `add_collision_meshes` loads and reloads the collision meshes of an app that does not simulate them:
  the editor's edited app, whose game systems never run.
- **A surface's color comes from its name** (`Color::of_name`, `fresnel_render`): a stable hash (FNV-1a) of the
  name picks one of eight colors told apart at a glance, the same on every machine, in every game, in the editor and
  in the demos. The overlay shows a legend of the surfaces it draws.
- The overlays are off at first, and turned on from the View menu; the grid's item is the tool bar's grid, disabled
  while playing.

## Consequences
- Play shows the overlays without changing anything in the game's app: a game's own debug lines and the editor's
  overlays never clear each other.
- Like the demo's lines, the overlays are never hidden by what stands in front of them: hidden edges show through.
  Their width stays the same whatever the zoom, and the selection's are brighter.
- egui paints each collision edge: thousands of segments for a hole of the test kit (733 triangles), cheap at the
  editor's frame rates. A level of tens of thousands of triangles would call for the renderer's lines instead.
- Two surfaces may share a color (eight colors, any names): the legend tells them apart, and the color of a surface
  never depends on the scene. The test kit's felt, wood and stone keep the demo's green, orange and grey.

## Alternatives considered
- **The renderer's `DebugLines`**: rejected; while playing, the editor would write into the game's world, where the
  game's own systems may clear them, and the selection could not be drawn wider.
- **A table of surface colors in the engine**: rejected; the engine does not know a game's surfaces.
- **Colors in the game's data** (beside each surface's friction): rejected for now; the edited app does not read the
  game's tuning files, and a name's color is enough for a debug view.
- **Colors by the order of the surfaces in the scene**: rejected; a surface's color would change as pieces are added.
