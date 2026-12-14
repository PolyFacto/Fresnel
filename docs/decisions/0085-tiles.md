# 0085 — Tiles: a pack setting gives a model's tile, what reaches beyond it is packed behind its neighbors

- **Status**: Accepted
- **Date**: 2026-12-14

## Context

[Issue #226](https://github.com/PolyFacto/Fresnel/issues/226): in the crypt, the **Normal** debug view showed dotted
lines of single pixels, magenta or cyan, across the floor's flags, along the seams between the ground's sprites. The
reflections of M9 read the normals ([ADR 0084](0084-reflections.md)): the lines would have shown in a polished
floor.

A model laid edge to edge with others of its like (a floor's tile, a lane's piece) **reaches a little under its
neighbors**, 5 cm in the test scene and the test kit, so that no gap opens between two sprites drawn at positions
between pixels. What reaches beyond the tile ends somewhere, cut, and the cut leaves faces: on the two sides
turned to the camera, a wall as high as the model is thick, its normals horizontal. That wall lies under the
neighbor's own surface, which hides it, but touches it along its top, where both are at the same depth. The depth
layers are stored in BC4 ([ADR 0041](0041-gpu-texture-compression.md)), which changes a depth by half a centimeter
on average: along that line, the wall won a pixel here and there. Measured in the light test scene, 1280 × 720,
without anti-aliasing: about 880 pixels of the floor showed a wall's normal.

The test kit had met the same seams ([issue #121](https://github.com/PolyFacto/Fresnel/issues/121)) and answered by
modeling: what reaches under a neighbor falls 1 cm and keeps the normals it had before. It still showed a dotted
column on a lane's side at every joint.

## Decision

- **A model's pack settings give its tile** ([ADR 0072](0072-per-asset-pack-settings.md)): `tile_m: (2.0, 2.0)`,
  its sides along the model's X and Y, in meters, centered on its origin. None when left out: most models are not
  laid edge to edge.
- **`pack` moves what lies beyond the tile farther from the camera**, in both depth layers: every rendered pixel is
  placed on its model from its place in the frame and its depth, and those lying more than 2 cm beyond the tile
  are stored 5 cm deeper along the view. The neighbor's own surface always wins there; what reaches beyond the
  tile shows only where there is no neighbor (between two pixels, at a floor's outer edge).
- **5 cm** is ten times what compression changes on average, and goes unseen where a floor ends. **The 2 cm left
  alone** keep the pixels the sprite shader filters at the tile's very edge, its mipmaps' included, at the model's
  own depth: no groove along the seams.
- **Nothing is rendered again**: the frames are as Blender rendered them, the setting is read at packing. Colors,
  normals and materials are untouched.
- **In Blender, the model only has to reach beyond its tile** (5 cm or more), with the pattern going on: how it
  ends there does not matter.
- **A decal's image has no tile**: it lies on what it lands on. The setting is ignored for one.
- The test scene's `ground` and the test kit's pieces are given their tile by their scripts.

## Consequences

- **No wrong normals along the seams**: the floor's 880 pixels are gone in the light test scene, and none shows in
  the crypt or the showcase's nave, on any preset; the kit's dotted columns are gone from the crypt (checked on Low
  and High).
- **Models a game tiles need one setting**, and no care in how their edges end. A tiled model without the setting
  shows the dotted lines again: [asset-pipeline.md](../asset-pipeline.md#tiles) says so.
- **At a floor's outer edge**, the last 3 cm of the floor lie 5 cm deeper than modeled: unseen in the picture; a
  shadow or a decal's box reaching exactly there is off by as much.
- **A tile is a rectangle along the model's axes**, centered on its origin. Hexagons, or tiles standing off their
  origin, would need more than two sides; no game asks for them.
- **The kit's pieces still fall 1 cm** where they reach under a neighbor: their models and renders are unchanged,
  and the fall no longer matters.

## Rejected alternatives

- **A modeling convention** (what reaches under a neighbor falls by 3 cm or more, keeping its normals): nothing to
  write in the engine, but a delicate thing to model by hand on every piece of every game, and forgetting it brings
  the dotted lines back. The founder prefers a setting to a convention ([ADR 0073](0073-shadow-casting-setting.md)).
- **Depths stored uncompressed, or in 16 bits**: the wall's top and the neighbor's surface are at the same depth
  as modeled; exact depths would leave the winner to rounding, at twice to four times the layers' memory.
- **A depth bias in the sprite shader** for the sprites of a tile: the shader does not know which of a sprite's
  pixels lie beyond its tile; telling it would take the tile and the direction per instance, to do each frame what
  packing does once.
- **No overlap, sprites drawn at whole pixels**: gaps come back as soon as the camera glides or zooms.
