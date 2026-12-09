# 0039 — Animated sprites: a component naming the animation, sheets derived from packed sprites, drawn through the sprite renderer, albedo only until the G-buffer

- **Status**: Accepted; the other layers' GPU formats are chosen by [0041](0041-gpu-texture-compression.md), at
  pack time; loading the albedo only is superseded by [0042](0042-gbuffer-pass.md): every layer is loaded and drawn
  into the G-buffer
- **Date**: 2026-12-09

## Context
`fresnel_tools pack` writes a packed sprite: a description (`PackedSprite`, `sprite.ron`) and one PNG per layer
and atlas page ([ADR 0038](0038-atlas-packing.md)). The engine must draw it: the frame of an animation at a given
time, from the rendered direction an entity faces, its anchor on the entity's position, and reload it when it is
re-exported ([ADR 0035](0035-hot-reload.md)). The sprite renderer already sorts, batches and interpolates sprites
([ADR 0026](0026-sprite-renderer.md)). Lighting, which needs the other layers, comes with M4: until then the
engine only loads 8-bit textures, and draws no G-buffer.

## Decision
- **`PackedSprite` is an asset** (`fresnel_assets`): its description is read as RON and **checked** (directions,
  animations with unique names and a frame rate above 0, the same frames in every direction, each frame on a
  page of the sprite and within it). A description that fails a check fails to load, with the problem named;
  the renderer then trusts every frame it names.
- **The pages are loaded by the renderer**, as textures, next to the description: `Assets::path` gives where it
  was loaded from. Only the **albedo** of each page is loaded. Normals, depth, ORM and emission are loaded with
  the G-buffer (M4), which chooses their GPU formats: loaded now, they would be cut to 8 bits and fill GPU
  memory for nothing.
- **`AnimatedSprite`** (`fresnel_render`), a component of the presentation: the packed sprite's handle, the
  animation's **name** (`&'static str`, Blender's action name), the time in seconds, the **heading** (a compass
  angle, as the camera's yaw) and a tint. `play(name)` starts another animation from its beginning, `face(direction)`
  sets the heading from a direction of the ground.
- **The renderer advances the time** each frame by the frame's duration, looping over the animation: animation
  is presentation, not simulation, and plays smoothly at any frame rate. Every animation loops.
- **The drawn direction is the rendered direction nearest the heading**, in the world: direction `d` of `N`
  faces `d × 360° / N` ([ADR 0037](0037-blender-sprite-rendering.md)), and sprites are rendered at the project's
  camera angle, which the camera keeps.
- **Sheets**: when a packed sprite becomes ready, or is reloaded, the renderer turns each of its frames into the
  `Sprite` it shows once (page texture, region, size in meters from the project's `pixels_per_meter`, anchor),
  through a mirror of the `Assets` store shared with the GPU textures. Each frame, picking an animated sprite's
  image is a name lookup and two index computations; it is then **gathered, sorted and batched with the other
  sprites**, through the same code.
- **The project settings are a resource**, from which the renderer reads the pixels per meter; the default
  settings when the game inserts none.
- **Mistakes are reported, never crash**: an animation the sprite lacks is reported (at most every 5 s) and its
  first animation plays; a packed sprite that failed to load is not drawn; a page that failed shows the
  checkerboard.

## Consequences
- An animated model from Blender walks in the engine, drawn by the existing renderer: sorting, batching,
  interpolation, the checkerboard and hot reload come with it. A sprite's frames share its pages, so animated
  copies of one sprite batch together.
- Preparing 10,000 animated sprites costs 0.46 ms per frame on every worker of the reference machine (0.33 ms for
  still ones), 100,000 cost 5.1 ms ([performance.md](../performance.md#animated-sprites)).
- Animation names are compared as text, a few comparisons per sprite and frame: negligible at these scales. Names
  must be known when the game is built (`&'static str`); Luau (M6) will need names made at run time, and will
  bring them (interned, or by index).
- A camera turning around the scene would need the yaw the sprites were rendered at: not supported until a game
  asks for it.
- Re-exporting a sprite may show a frame or two of the new description over the old atlas, while the atlas
  decodes: development builds only.
- No animation event, no one-shot animation, no blending between animations: they come with the gameplay that
  needs them (M6).

## Rejected alternatives
- **Loading every layer now**: wrong formats (8 bits for 16-bit normals and depth) and GPU memory without use
  until M4.
- **A component holding a `Sprite` the game updates**: every game would compute frames, directions and anchors
  itself.
- **Writing a `Sprite` component from the animated one each frame**: needs both components on every entity, and a
  placeholder texture while the packed sprite loads.
- **Animations named by hash or by index**: a hash cannot be printed in a message; an index is only known once
  the sprite is loaded, after the entity is spawned.
- **Time advanced by the simulation**: ties a cosmetic loop to the tick rate, and makes it jump between ticks.
- **The pixels per meter in each packed sprite**: would let sprites have their own resolution, but changes the
  contract of the render script and the packer for no current need.
