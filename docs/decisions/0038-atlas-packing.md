# 0038 — Atlas packing: one atlas per sprite, trimmed frames in a skyline layout shared by every layer, a RON description in `fresnel_assets`

- **Status**: Accepted; the pages' formats are superseded by [0041](0041-gpu-texture-compression.md): compressed
  `.ftex` files in place of PNG; the 1-pixel gutter by [0048](0048-sprite-mipmaps.md): 8 pixels, for mipmaps
- **Date**: 2026-12-09

## Context
The render script writes one PNG per layer, direction and frame ([ADR 0037](0037-blender-sprite-rendering.md)):
1,600 files for the test model, each a square frame mostly empty around the model. The engine must load a sprite
in one go, with few textures ([ADR 0026](0026-sprite-renderer.md): a texture change costs a draw call), and the
layers will be block-compressed later ([issue #62](https://github.com/PolyFacto/Fresnel/issues/62),
[ADR 0032](0032-image-decoding-file-watching-texture-compression.md): 4 × 4 blocks). Sprites are sampled with
linear filtering ([ADR 0030](0030-smooth-camera-motion.md)). Re-exports must change only what changed, for git and
for hot reload ([ADR 0035](0035-hot-reload.md)).

## Decision
- **A `fresnel_tools pack` command** packs one rendered sprite into its own directory: one PNG per layer and atlas
  page (`<layer>_<page>.png`), and a description, `sprite.ron`. **One atlas per sprite**: it reloads alone, and a
  sprite's frames are drawn from the same textures.
- **Frames are trimmed** to the pixels the model covers, read from the albedo's alpha; every layer is cut the same
  way and placed at the same spot, so a frame lies at the same place in every layer of its page. A frame covering
  nothing takes no room.
- **Layout**: each frame takes a slot of its size plus at least **1 empty pixel** on its right and bottom (linear
  filtering reads one pixel beyond an edge), rounded up to whole **4 × 4 blocks**: frames start on a block's
  corner, pages are whole blocks, and no block mixes two frames. Slots are placed tallest first by a **skyline**
  packer, each where its bottom is highest, then leftmost. The page width giving the smallest area is searched
  (ties: squarer, then narrower).
- **Pages of at most 4096 × 4096 pixels**: frames that do not fit in one fill whole pages, the rest goes on the
  next one.
- **The description** (`PackedSprite`) gives the page sizes, the depth range, the directions, and per animation its
  frame rate and, direction by direction, each frame's page, position, size and anchor (from the frame's corner,
  possibly outside it). Its type lives in **`fresnel_assets`**: the tool writes it, the engine reads it (#60),
  through one definition.
- **Layers keep the rendered formats** (8 or 16 bits per channel), uncompressed until #62. Empty pixels are
  transparent, and farthest in depth.
- **Deterministic**: the same frames give the same bytes (stable sort, no metadata, no path or date in the
  description). A file already holding the bytes is **not rewritten**; pages of a former, larger pack are removed.
- **Packed in-house** (ADR 0003): a skyline packer is about a hundred lines.

## Consequences
- The test model's 320 frames fit one page of 2652 × 536 pixels: 8% of the rendered pixels, packed in 1.4 s.
- A sprite is a handful of files the engine loads at once; re-packing an unchanged sprite touches no file, and a
  running game reloads nothing.
- Every distinct sprite on screen is at least one texture: a draw call per run of it in depth order. Atlases shared
  by several sprites are possible later, if measurements ask for them.
- A frame changing size moves others: a re-export of one animation may rewrite the whole page.
- The 1-pixel margin is enough without mipmaps; #62 widens it if mipmaps are needed.
- A frame larger than a page (more than 4095 pixels on a side with its margin) is refused.
- Identical frames (a still idle) are stored once each; merging them is possible later if memory asks for it.

## Rejected alternatives
- **A grid of equal cells** (a classic sprite sheet): simple, but every cell keeps the empty space of the largest
  frame, several times the memory.
- **Shelf packing**: simpler, but wastes the space above shorter frames of a row.
- **MaxRects**: slightly denser, at several times the code and time; sprite frames are similar in size, where a
  skyline is close to it.
- **One atlas for every sprite of a game**: fewer textures, but any re-export rewrites everything, and sprites can no
  longer be loaded or reloaded alone.
- **Per-layer layouts**: no gain, since every layer covers the same pixels, and the engine would need five
  descriptions.
- **A packing crate** (`rectangle-pack`, `crunch`): a dependency for a hundred lines, outside the allowlist.
