# 0077 — The editor's grid drawn by the renderer, under the sprites, out to the view's edges, with the world's axes

- **Status**: Accepted
- **Date**: 2026-12-13

## Context

[Issue #177](https://github.com/PolyFacto/Fresnel/issues/177), asked by the founder during #171: the scene view's grid
(#141) was an aid to placing only, hidden unless placing or turned on in the tool bar: eight cells around the cursor on
the plane's height, painted by the editor with egui over the scene's picture, as every overlay is
([ADR 0070](0070-editor-overlays.md)). The founder wants a grid as 3D tools have one, which also shows where a prefab's
origin is: #171 dropped its own cross, which read as a gizmo.

The founder chose, among the leads of the issue:

- **Under the sprites, faintly visible through them**, rather than over everything or hidden entirely as in Blender.
  The test kit's felt lies 10 cm above the ground (its stone base): a grid hidden by what stands on it would vanish
  under the whole hole.
- **Shown by default**, discreet; the tool bar still turns it off.
- **A brighter line every 10 cells**, as Blender and Unreal draw them.
- **No fading towards the view's edges**: only the lines too dense for the zoom fade.

Painting with egui cannot be hidden by the sprites: the editor knows nothing of the depth the G-buffer holds. A grid
reaching the view's edges at any zoom is also thousands of segments, which thin out badly as the view zooms out.

## Decision

- **The renderer draws the grid** (`render.grid`, `grid_pass.rs`, `grid.wgsl`): one triangle covering the scene's
  image, its fragment shader finding where each pixel's ray meets the plane. What the editor asks for travels with the
  rest of what it marks on the scene: `SceneSelection::grid`, a `SceneGrid` (the plane's height, a cell's side), `None`
  for no grid; `render` (a game's frame) never draws one. Drawn after the debug lines, before the silhouettes of what
  shows through and the selection's outline; made the first time a grid is asked for. This reverses
  [ADR 0070](0070-editor-overlays.md) for the grid only, for a new reason: the depth. The other overlays stay the
  editor's.
- **Lines between the cells**, half a cell from their centers, where the snapping puts things: a line per cell, white
  at 4 %, then every 10 cells at 10 %, then every 100. Each level fades out as its lines close in, from 24 pixels
  apart down to 6, so that the grid never turns into a grey fog; one pixel wide, smoothed from the derivatives of the
  plane's coordinates. The lines are drawn where the camera stands, without the temporal anti-aliasing's jitter: still
  as the picture settles.
- **The world's axes**: X red and Y green, 2 pixels wide, at 75 %, through the origin on the plane. The kit's pieces
  are centered on cells, so the axes cross the middle of a row of cells: a prefab's origin lies at the center of the
  cell (0, 0).
- **Under the sprites**: where the G-buffer's depth shows a surface more than 1 cm in front of the plane (compared
  where the jittered G-buffer sampled), the grid shows at 30 % of its opacity. What lies on the plane (a floor at its
  height, its grain) does not hide it.
- **Shown by default**; the tool bar's and the View menu's Grid hide it, except while placing. While playing, no grid.
  The editor still outlines the cell under what is placed (`Grid::paint_cell`), over the picture.
- The look (opacities, widths, colors, the margin) is the shader's constants, tuned on the founder's demo.

## Consequences

- The grid reaches the view's edges at every zoom, from 0.5 m to 500 m of view height, smooth and steady, readable over
  the lit felt and over the night's black.
- The plane's height in the tool bar moves the grid: raised to the felt's 10 cm, it lies on the course, hidden only by
  the rails, the posts and the tree.
- Cost on the reference machine, a scene view of 2065×885 pixels (about 1080p's area): 0.03 ms. Only in the editor.
- The opacities are low because the image blends in linear light: 4 % white over black shows as a grey of 22 % once
  encoded.
- The grid's edges with what stands in front follow the jittered G-buffer: they may move by a pixel from frame to frame,
  as the silhouettes' do (ADR 0076).

## Rejected alternatives

- **Painted by the editor with egui, as before**: rejected; it cannot be hidden by the sprites, and a grid to the view's
  edges would be thousands of segments, with no smoothing as they close in.
- **The renderer's `DebugLines`**: rejected for the reasons of ADR 0070 (the game's world while playing), and they are
  drawn over everything.
- **Hidden entirely by what stands in front** (Blender): rejected by the founder; it vanishes under the course.
- **Lines through the cells' centers**, the origin on a line: rejected; the lines would cross the pieces snapped to the
  cells instead of framing them.
