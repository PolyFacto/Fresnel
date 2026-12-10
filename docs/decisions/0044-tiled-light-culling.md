# 0044 — Tiled light culling: exact view boxes, lists in the lights' order, the brightest kept beyond the limits

- **Status**: Accepted; the `LightCulling` resource superseded by [0051](0051-quality-presets.md), a field of
  `RenderQuality`
- **Date**: 2026-12-09

## Context
Deferred lighting ([ADR 0043](0043-deferred-lighting-and-light-units.md)) evaluated every point light at every
pixel, 64 at most: about 1.4 µs per megapixel per light on the reference GPU, whether the light reached the pixel or
not. The target games want hundreds to thousands of lights at once (projectiles, spells, embers), each small, and
the minimum GPUs have a twentieth of the reference's power ([ADR 0011](0011-hardware-targets.md)).
[ADR 0005](0005-deferred-pbr.md) chose tiled light culling for that
([issue #78](https://github.com/PolyFacto/Fresnel/issues/78)). This fixes how tiles are bounded and tested, what
their lists hold, the limits and what happens beyond them.

## Decision
- **A compute pass between the G-buffer and the lighting** (`render.light_culling`): a workgroup of 16×16
  invocations per tile of **32×32 pixels** (each reads 4 pixels' depth). It takes the tile's nearest and farthest
  depths from the G-buffer (tiles showing nothing list nothing), then tests every point light in view against what
  the tile shows.
- **The test is exact**, because the camera is orthographic: what a tile shows between its two depths is a box
  aligned with the view, not a frustum. A light touches the tile when its sphere (its `range_m`, plus 1 mm against
  rounding) touches the box: the distance from its center to the box, along the screen's right, up and depth.
- **Lists keep the lights' order.** The lights of a batch (one per invocation) are ranked within it from a bit per
  invocation, so a tile lists its lights in the order of the lights' buffer, whichever invocation runs first. The
  lighting then adds the same lights in the same order as without culling, and those left out add exactly zero:
  **the culled picture is identical, bit for bit, to the unculled one** (checked by a shader showing their
  difference a million times amplified: black everywhere).
- **The brightest first.** The presentation (`render.lights`) sorts point lights each frame by luminous power, then
  by entity index; the renderer keeps those the camera may show (a sphere-against-view test on the CPU). Order is
  priority: what is left out beyond a limit is always the dimmest, the same from frame to frame.
- **Limits, in a resource**, `LightCulling`, that the quality presets (#81) will set:
  - `max_point_lights` (4,096 by default): lights in view lighting the frame; beyond, the dimmest are left out,
    with a warning every 5 s. 32 bytes of GPU memory each.
  - `max_lights_per_tile` (256 by default): beyond, a tile lists its brightest, the culling counts the tiles that
    overflowed (`render.light_tiles_full`) and the most lights touching a tile (`render.lights_per_tile_max`), read
    back a few frames later without waiting, and a warning is logged every 5 s. 4 bytes per tile each: 2 MB at
    1080p, 8 MB at 4K. Clamped (with a warning) to what a storage binding of the GPU holds.
  - `is_enabled`: off, every pixel reads every light, for comparison.
- **Lists in one storage buffer**: for each tile, how many lights touch it (more than it lists when it overflows),
  then their indices. The lighting and the output read it; the culling writes it.
- **A heat map** in the debug view (F4, after the light alone): the lights each tile lists, from blue (one) through
  green and yellow to red (the most a tile takes), on a logarithmic scale, over the picture in grey; magenta where
  a tile overflows.
- **Readback shared with the GPU timer**: the ring of mapped buffers that brought timestamps back (ADR 0029) now
  serves both (`readback.rs`); the renderer polls the device once per frame.

## Consequences
- What a light costs no longer depends on the screen, only on the pixels it reaches: 4,096 lights in the test
  hall at 1080p cost 0.37 ms of GPU (culling and lighting) instead of 11.4 ms, at 4K 1.25 ms instead of 43 ms
  ([performance.md](../performance.md#tiled-light-culling-78-december-2026)).
- The culling costs about tiles × lights: 0.05 ms at 1080p and 0.17 ms at 4K for 4,096 lights, 0.18 and 0.91 ms
  for 16,384, on the reference GPU; at a twentieth of its power, the Low tier will want around a thousand lights
  at most.
- **Depth discontinuities cost**: a tile over a pillar's edge spans the pillar and the floor far behind it, so its
  box is deep and it lists every light in between; such tiles take the most lights (the red edges of the heat map).
  Splitting the depth range (2.5D culling) is the remedy, if games show it matters.
- The sort by brightness costs the CPU about 33 ns per light (0.13 ms for 4,096, on one core): fine up to the
  limit; 65,536 lights would take 2.5 ms and want a parallel sort.
- The culling pass runs even with nothing to light, for its depth bounds: 0.01 ms at 1080p.
- Debug views and measurements can rely on the lists: the light stress demo measures with and without culling.

## Rejected alternatives
- **Tiles of 16 or 64 pixels**: 16 doubles to quadruples the culling's cost for a slightly cheaper lighting; 64
  lists so many lights per tile that the lighting costs more than the culling saves, up to tens of thousands of
  lights. 32 was the cheapest at every resolution measured with up to 16,384 lights.
- **Clustered culling** (tiles split in depth slices): suits 3D scenes seen in perspective with long depth
  ranges; an orthographic 2.5D view has short ranges per tile, except at silhouettes, which 2.5D culling would
  address more cheaply if needed.
- **Lists in the order invocations find lights** (an atomic counter per tile): simpler, but the order changes from
  frame to frame and with the GPU, which makes sums differ in their last bits and the lights kept beyond a limit
  arbitrary.
- **Culling and lighting in one compute pass**: the light buffer (`Rg11b10Ufloat`) cannot be written as a storage
  texture at the minimum limits, and the heat map reads the lists anyway.
- **Leaving out the lights far from the camera's target first**: brightness is what the eye misses; a dim light
  close by matters less than a bright one.
