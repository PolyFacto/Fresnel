# 0026 — Sprite renderer: an engine `Position` that keeps the previous tick, sprites prepared by presentation systems, sorted back to front and batched by runs of a texture

- **Status**: Accepted; the whole-pixel camera is superseded by [0030](0030-smooth-camera-motion.md), the textures
  resource by [0034](0034-asset-loading.md), the draw order and the batches as runs of a texture by
  [0042](0042-gbuffer-pass.md) (opaque sprites, a depth buffer, batches by material)
- **Date**: 2026-12-08

## Context
M2's visible result is thousands of moving sprites drawn in a handful of draw calls
([issue #35](https://github.com/PolyFacto/Fresnel/issues/35)). Four questions come with it:

- **Where a sprite is.** The renderer must know where to draw each sprite, and draw it between two ticks to move
  smoothly at any frame rate ([app.md](../architecture/app.md#interpolation)): it needs the position at the
  current tick and at the previous one. The engine had no position component; each demo declared its own.
- **Who prepares the frame.** Gathering, interpolating and sorting thousands of sprites is CPU work that should
  run on every core, and be testable without a GPU.
- **In which order.** Sprites are blended over what is behind them (alpha), so they must be drawn from the
  farthest to the nearest; per-pixel depth only comes with the G-buffer in M4.
- **How few draw calls.** One draw call per sprite does not scale; one per texture is the goal.

## Decision
- **`fresnel_app::Position`** is the engine's component for where an entity stands, in meters: `current`, which
  the simulation reads and writes, and the position at the start of the tick, which the app records itself in the
  simulation's first stage (`app.track_positions`, a parallel copy) before the game's stages. `Position::new`
  starts both at the same point (an entity appears without sliding in); `teleport` moves both (no slide over a
  tick); `interpolated(t)` gives `previous + (current - previous) × t`. It is not on every entity: entities
  with no place in the world (rules, timers, quests) do without, at no cost.
- **`fresnel_render` depends on `fresnel_app`**, to read `Position` and `FrameTime`: presentation depends on
  simulation, never the other way, so a dedicated server still builds without rendering.
- **Preparation is a presentation system**, `render.sprites` in the stage `render.prepare`, which the windowed
  runner adds after the game's stages (`fresnel_render::add_render_systems`). It gathers the sprites in
  parallel (`par_map_into`), sorts them with the job system's new `parallel_sort`, and puts them in draw order
  into a resource that the renderer copies to the GPU. Its buffers are reused from frame to frame.
- **Draw order**: the farthest first along the camera's view (the anchor's depth); at equal depth by texture,
  then by entity index, so that the order of equals never changes from one frame to the next (top-down views put
  everything on the ground at one depth). The key is a single 128-bit integer (depth, texture, entity index,
  row): fast to compare. `fresnel_ecs::Entity::index` was added for it.
- **Batches are runs**: a draw call covers consecutive sprites of the sorted list that share a texture. Sprites
  are instanced quads (4 corners, one 56-byte instance each) facing the camera, `size` meters wide and high,
  standing on their `anchor`.
- **Textures are built in code** (`Texture::from_fn`, `Textures::add` → `TextureId`), copied to the GPU before
  the first frame that follows; image files come with the asset pipeline (M3) (superseded by
  [ADR 0034](0034-asset-loading.md): textures are assets, `Assets<Texture>` and `Handle<Texture>`, loaded from PNG
  files or added in code). sRGB colors, alpha not
  premultiplied, linear filtering, no mipmaps.
- **The camera moves by whole pixels** (superseded by [ADR 0030](0030-smooth-camera-motion.md): it moves
  smoothly): the world's origin always shows on a pixel corner, so what stands still
  in the world keeps its pixels while the camera moves. Moving sprites keep sub-pixel positions: pre-rendered 3D
  art is not pixel art, and snapping it would make slow motion step.
- **The view's WGSL declaration is shared** by concatenation at compile time (`with_view!`: `concat!` of
  `include_str!`), the in-house step [ADR 0025](0025-wgsl-shaders.md) foresaw.

## Consequences
- Games spawn `(Position::new(at), Sprite::new(texture, size))` and nothing else: no system to add, no
  interpolation to write. Physics, scripts, scenes and the editor will share the same `Position`.
- **Draw calls depend on the mix of textures along the depth order**, not only on the number of textures: two
  textures interleaved in depth cost a draw call per run. Atlases (M3) put most sprites on few textures; with
  the G-buffer's per-pixel depth (M4), opaque sprites need no sorting and the draw calls become one per texture.
- Preparing 10,000 sprites takes about 0.3 ms on the reference machine, 100,000 about 3 ms
  ([performance.md](../performance.md)); the sort is the largest part.
- Every simulated `Position` is copied once per tick, whether drawn or not (12 bytes, in parallel).
- `Position` holds a translation only: no rotation, scale or parent. Pre-rendered sprites take their direction
  from the image drawn; the rest comes when a game needs it.

## Rejected alternatives
- **Each game keeps its own previous position**: the same code in every game, and silent mistakes (stuttering
  motion on fast displays, sprites sliding in from the origin when spawned).
- **`Position` and `PreviousPosition` as two components**: smaller rows for systems that only read the current
  position, but a sprite spawned without the second one, or with it at the origin, shows the same silent
  mistakes.
- **Preparation inside the renderer**: the renderer has no job system and no way to create queries; outside the
  schedule it would not appear in the profile per system, nor run headless in tests.
- **One draw call per texture regardless of depth**: wrong blending wherever sprites of different textures
  overlap. A texture array or bindless textures would give one draw call for everything, but need same-size
  textures or optional GPU features the minimum targets lack (ADR 0011).
- **Sorting by depth alone, with the query's order for ties**: the order of equals changes whenever an entity is
  despawned elsewhere, and overlapping sprites flicker.
