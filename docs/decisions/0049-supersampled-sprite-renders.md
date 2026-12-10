# 0049 — Supersampled sprite renders: frames rendered twice as large, reduced by the packer layer by layer

- **Status**: Accepted
- **Date**: 2026-12-10
- **Reopens**: [ADR 0037](0037-blender-sprite-rendering.md)'s "no edge blending", which rejected rendering larger
  and scaling down in the packer "until sharp edges look wrong once the engine smooths them"

## Context
[ADR 0037](0037-blender-sprite-rendering.md) renders every pixel of a sprite at its center: each pixel is one
surface, so that the G-buffer never blends a normal, a depth or a material with empty space. Edges were to be
smoothed by the engine after lighting.

With anti-aliasing ([ADR 0047](0047-anti-aliasing.md)) and mipmaps ([ADR 0048](0048-sprite-mipmaps.md)) in, the
founder still saw fine detail shimmer as the camera drifts: in the lit image, the light alone, the normals and the
roughness, not in the albedo. The edges **inside** the model (a pillar's flutes, the joints between floor tiles, a
barrel's staves) are stair-stepped in the rendered normals and materials, a pixel one surface or the other. The
engine's anti-aliasing only finds silhouettes; mipmaps cannot take out aliasing baked into the full size, which the
engine reads at 1080p and above. Fullscreen at 1440p, sprites are drawn at about one texel per pixel: the mipmap
bias changed nothing there.

## Decision
- **`fresnel_tools render` renders frames twice as large** as they are packed (`SUPERSAMPLING = 2`), with the same
  camera framing: the render script still gives each rendered pixel one surface (a 0.01 pixel filter). Samples are
  divided by four, so that a packed pixel still averages 64 for the ambient occlusion.
- **The rendered sprite's description says it**: `supersampling: 2`, the frames' size and anchor as rendered,
  multiples of it. Left out, it is 1: a tool rendering at the packed size still packs as before.
- **The packer reduces each frame** to its packed size before trimming it, as a mipmap level is made: coverage
  averaged, every other value averaged over the covered rendered pixels only (colors as linear light, normals as
  directions, then made unit). A pixel is covered where the model covers at least half of it, as the sprite shader
  decides, and then wholly: the albedo's alpha stays 0 or 1.
- **Only the reduction is new**: trimming, layout, mipmaps, compression and the engine are unchanged.

## Consequences
- Edges inside the model are anti-aliased in every layer, and their light with them; silhouettes stay sharp, still
  smoothed by the engine after lighting.
- No cost in the game: packed sprites have the same size, memory and draw cost.
- Rendering takes about 2.5 times longer (the test model: 4 min 22 s → 11 min; packing it 28 s → 45 s,
  [performance.md](../performance.md#supersampled-sprite-renders-92-december-2026)), and rendered frames take four
  times the disk: they stay in the game's repository or out of it, never in the shipped game.
- Detail a texel wide pulses a quarter less as the camera moves less than a pixel, not none: drawn at a texel per
  pixel, it is sharp on a pixel's center and blended between two. Only temporal anti-aliasing removes that
  ([issue #94](https://github.com/PolyFacto/Fresnel/issues/94)).
- Every sprite must be rendered again; former renders, without `supersampling`, still pack, as before.
- Where the model covers a pixel from two depths (an arm in front of the body), the pixel's depth is their mean:
  what a pillar crossing the model cuts at moves by less than a pixel.
- The highlights of polished metal still shimmer: their light changes faster than a pixel, which no texture filter
  holds ([issue #95](https://github.com/PolyFacto/Fresnel/issues/95)).

## Rejected alternatives
- **A wider pixel filter in Cycles**: it blends every pass, silhouettes included, where depth and normals would be
  averaged with empty space.
- **Supersampling four times**: sixteen times the pixels to render and read for a smaller gain; four rendered
  pixels in a packed one already give an edge five shades instead of two.
- **Temporal anti-aliasing alone** ([issue #94](https://github.com/PolyFacto/Fresnel/issues/94)): it may still
  come for what moves, but costs every frame, and ghosts; aliasing baked into the sprites is better removed once,
  when packing.
- **A heavier mipmap bias**: it blurs everything, and changes nothing where the full size is read.
