# 0048 — Sprite mipmaps: three levels made by the packer, each layer filtered as what it means, trilinear sampling with a bias

- **Status**: Accepted
- **Date**: 2026-12-10

## Context
At 128 pixels per meter, a packed sprite shows about 1.3 texels per screen pixel at 1080p, up to 1.8 on the Steam
Deck. Without mipmaps ([ADR 0041](0041-gpu-texture-compression.md)), each screen pixel samples a slightly different
texel as the camera drifts, and detail a texel wide (a pillar's flutes, a barrel's staves, the floor's joints)
appears, vanishes or thickens from frame to frame. Edge anti-aliasing cannot help: the shimmer is inside the
sprites, not on their silhouettes ([ADR 0047](0047-anti-aliasing.md)). Snapping the camera to whole pixels removed
it, but made scrolling step, which the founder turned down ([issue #91](https://github.com/PolyFacto/Fresnel/issues/91)).

Constraints: pages are block-compressed (BC7, BC4) and octahedral RG8 normals; a pixel's coverage is the albedo's
alpha, tested against a half; the layers other than albedo hold no meaning where the model is absent; pages hold
many frames, a gutter apart ([ADR 0038](0038-atlas-packing.md)).

## Decision
- **`fresnel_tools pack` gives every page three levels**: the full size, its half and its quarter. Sprites are
  steadied by the half; the quarter leaves room to zoom out (clean up to 4 texels per pixel). The number lives in
  one place of the packer (`MIP_LEVELS`), for per-asset overrides ([issue #73](https://github.com/PolyFacto/Fresnel/issues/73)).
- **Each layer is filtered as what it means**, two by two pixels:
  - coverage (the albedo's alpha) is averaged: a pixel of a smaller level is covered by its share;
  - colors, depth, ORM and emission are averaged over the covered pixels only, weighted by their coverage, so
    that the empty space never blends into the model's edges; sRGB colors are averaged as linear light;
  - normals are averaged as directions over the covered pixels, then made unit again (RG8 holds a direction).
- **Empty pixels near the model are filled** from the nearest covered pixel (rings of 8 neighbors), in every layer
  and level (the albedo's color, not its alpha), up to 4 pixels away: every block holding a pixel next to the
  model is filled whole, which is what filtering and block compression read. This replaces ADR 0041's block-mean
  fill, and gives the albedo's edges their own color where they were blended with black.
- **Gutters of two pixels of the smallest level**: 8 pixels between frames for three levels (ADR 0038's was 1).
  The pixel beyond a frame's edge, at every level, is then nearer that frame than the next one, so it is filled
  from it. Frames still start on 4-pixel blocks; pages are multiples of 16 pixels, whole blocks at the quarter.
- **`.ftex` version 2**: the header (20 bytes) gives the number of levels; the levels follow each other from the
  full size. Version 1 is refused, asking for a new pack.
- **The renderer uploads every level** and samples pages with trilinear filtering (the two nearest levels).
- **`MipmapBias`**, a resource of the game, biases the level read (`textureSampleBias` in the G-buffer pass,
  through the view's uniform: WebGPU samplers have no bias). Default **0**, chosen by the founder in the test scene
  with the camera drifting, against ±0.25 and ±0.5; −16 reads the full size alone, as before.
- **Losses are measured at every level**, and logged for the full size and the mipmaps apart; coverage changes at
  the full size only, where coverage is 0 or 1.

## Consequences
Measured on the test content (5 props and the test model, 128 pixels per meter, release build; details in
[performance.md](../performance.md#sprite-mipmaps-92-december-2026)):

- **GPU memory of sprites: +47%** (35.8 to 52.7 MiB): +31% for the levels, the rest for the wider gutters. The
  test model's page grew from 3692 × 1488 to 3536 × 1760 pixels.
- **`render.gbuffer` did not change** (0.021 ms at 1280×800, 0.044 ms at 1080p, about 0.17 ms in 4K).
- **Packing the test model takes 28 s instead of 18 s** (45 s once its frames are rendered twice as large,
  [ADR 0049](0049-supersampled-sprite-renders.md)).
- **Quality at the full size is kept**: albedo PSNR 52.6 dB (54.0 before), no pixel changing coverage, other
  layers equal or better. The mipmaps lose more (albedo 43.6 dB, ORM 43.1 dB on the test model), at a scale where
  less detail shows.
- **The scenery's fine detail shimmers much less.** What still shimmers is the highlights of metal: averaged
  normals are smoother than the pixels they come from, and the highlight stays thinner than a pixel. That is
  specular anti-aliasing's work ([issue #95](https://github.com/PolyFacto/Fresnel/issues/95)); since RG8 stores a
  direction, the measure of how much normals varied must be carried by the packer (a wider roughness in the ORM's
  mipmaps, for instance).
- Packed sprites made before must be packed again.
- Thin parts (a leg a texel wide) cover half their pixels at the half size: at the default zoom, trilinear
  filtering keeps them above the threshold; a game zooming out further may need coverage-preserving alpha.

## Rejected alternatives
- **Snapping the camera to whole pixels**: steady, but scrolling steps (#91).
- **Mipmaps made by the GPU at load time**: pages are block-compressed, and each layer needs its own filtering
  weighted by coverage; the packer does it once, and measures what compression lost.
- **Averaging every pixel alike**: the empty space blends into the edges: dark or colored fringes, depth pulled
  toward the far plane, normals tilted.
- **Two levels**: about 7 points of memory less, but the Steam Deck (1.8 texels per pixel) would already read the
  last level.
- **A full chain of levels**: the gutters would double with each level, for zooms no game asks for.
- **Slots aligned to 16 pixels**, so that no block of the quarter mixes two frames: more memory, where sharing a
  block only costs compression accuracy at the edges, which the losses measure.
- **Filling the whole page from the nearest pixel**: the same result where filtering reads, but block compression
  took 36 s instead of 28 s for the test model, encoding empty space.
