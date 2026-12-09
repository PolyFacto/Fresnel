# Rendering architecture

> Crate `fresnel_render`. See also: [ADR 0002 (wgpu)](../decisions/0002-wgpu.md), [ADR 0004 (pre-rendered 2.5D)](../decisions/0004-pre-rendered-2-5d-sprites.md),
> [ADR 0005 (deferred + PBR)](../decisions/0005-deferred-pbr.md), [ADR 0024 (GPU device and surface)](../decisions/0024-gpu-device-surface-and-frame-pacing.md),
> [ADR 0025 (WGSL shaders)](../decisions/0025-wgsl-shaders.md), [ADR 0026 (sprite renderer)](../decisions/0026-sprite-renderer.md),
> [ADR 0029 (GPU pass timings)](../decisions/0029-gpu-pass-timings.md), [ADR 0031 (profiling overlay)](../decisions/0031-profiling-overlay.md),
> [ADR 0039 (animated sprites)](../decisions/0039-animated-sprites.md).

## Principle: sprites that behave like 3D

Characters, props and environments are modeled in 3D in Blender, then **rendered to images** from several directions,
**with all their material layers** (see [asset-pipeline.md](../asset-pipeline.md)).
The engine draws these sprites into a **G-buffer**, then computes lighting like a deferred 3D engine.

Consequences:
- thousands of animated entities at minimal cost;
- **per-pixel depth** solves isometric sorting (what is in front of what) and enables real shadows;
- the same pipeline will later accept 3D meshes (greybox primitives, possibly full models).

## Projections

The camera is **orthographic** with a configurable angle: isometric (main projection), top-down, side view.
**The camera angle is a per-project setting** (elevation, and yaw if needed), not an engine constant.
Each game picks its own: e.g. ≈ 30° elevation (2:1 dimetric, the classic "game isometric"), ≈ 35.26° (true isometric),
or steeper for more ground readability. Lower angles show more of characters and walls; higher angles show more ground.
Sprites must be rendered in Blender **at the project's angle**: `fresnel_tools render` reads it from the project
settings (`project.ron`, [asset-pipeline.md](../asset-pipeline.md#project-settings)) and passes it to the Blender
render script ([asset-pipeline.md](../asset-pipeline.md#rendering-sprites-from-blender)), and the game reads it too,
through `Camera::for_project`.
Changing the angle mid-project means re-rendering all assets (automated, but costly in time), so each game should
settle its angle early, ideally by prototyping with greybox primitives.

### Camera

Implemented ([issue #34](https://github.com/PolyFacto/Fresnel/issues/34)). The `Camera` resource is what the window
shows; the renderer uses `Camera::default()` when the world lacks it. A game inserts
`Camera::for_project(&ProjectSettings::load("project.ron")?)`: looking at the origin, at the angle of its project
settings ([ADR 0036](../decisions/0036-project-settings.md)). `Camera::default()` is the default project's camera.

| `Camera` field | Meaning | Default |
|---|---|---|
| `target` | The point of the world at the center of the window, meters | Origin |
| `angle` | `CameraAngle`: `elevation` (0 = side view, π/2 = top-down) and `yaw` (compass heading: 0 faces +Y, π/2 faces +X), radians | `DIMETRIC` |
| `view_height` | The zoom: meters of the world a 16:9 window's height shows, across the view (not along the ground); smaller zooms in | 20 m |

| `CameraAngle` preset | Elevation | Yaw | What it gives |
|---|---|---|---|
| `DIMETRIC` | 30° | 45° | 2:1 dimetric, the classic "game isometric": a ground square looks twice as wide as high |
| `ISOMETRIC` | atan(1/√2) ≈ 35.26° | 45° | True isometric: the three axes look equally long |
| `TOP_DOWN` | 90° | 0° | +X right, +Y up the screen, like a map |
| `SIDE` | 0° | 0° | +X right, +Z up the screen; the ground is seen edge-on |

With a yaw of 45°, the camera faces +X+Y: +X runs up-right on the screen, +Y up-left, and the origin's corner of
a square points at the viewer.

**Smooth motion.** The target shows exactly at the window's center, between pixels if need be: the camera moves
smoothly at any speed, and a sprite it follows stays still on the screen. What stands still in the world falls
between pixels as the camera moves; linear filtering of pre-rendered art makes that a slight, steady softening,
not a shimmer ([ADR 0030](../decisions/0030-smooth-camera-motion.md)).

**Window shape and resolution.** The visible area always contains the 16:9 area `view_height` gives: a 21:9
window shows more on the sides, a 16:10 one (Steam Deck) or 4:3 one more above and below. A game is designed for
the 16:9 area and nobody sees less of it. The same amount of world shows at every resolution: 4K is sharper than
1080p, not wider.

**Screen ↔ world.** `camera.view(viewport)` gives a `CameraView` for a viewport of that many physical pixels (the
window, `WindowState::width()` × `height()`; later an editor panel). Screen positions are physical pixels from the
top-left corner, y going down, as the window reports the cursor (`WindowState::cursor_position()`).

| `CameraView` method | Gives |
|---|---|
| `world_to_screen(point)` | Where a world point shows |
| `screen_ray(pixel)` | The `Ray` (`fresnel_core::math`) into the world under a pixel, along the view |
| `ground_point(pixel)` | The point of the ground (Z = 0) under a pixel: where the cursor aims; `None` in side view |
| `view_projection()` | The world-to-clip matrix the GPU uses |

The view depends on nothing but the camera and the viewport's size, so the editor can drive its own cameras.
Internally the eye stands 1000 m back from the target along the view: what lies within 1000 m of the target,
in front or behind, is drawn. The projection follows wgpu's clip space (depth from 0 to 1, y up).

## G-buffer (proposal)

| Layer | Content |
|---|---|
| Albedo + alpha | Base color |
| Normals | Surface orientation |
| Depth | Pixel depth = sprite anchor depth + offset read from the sprite's depth map |
| Roughness / metallic / AO | PBR properties |
| Emission | Glowing parts (HDR) |

Exact formats will be chosen during implementation (compactness vs precision).

## Pipeline stages

1. **G-buffer pass**: opaque sprites (alpha test) and static meshes.
2. **Shadows**: reconstruct world positions from depth, then compute shadows against that geometry. Exact technique to be prototyped.
3. **Direct lighting** in deferred, PBR (GGX / Cook-Torrance), with **tiled light culling** to support hundreds of lights.
4. **Global illumination** with **radiance cascades** (dedicated milestone, after direct lighting).
5. **Reflections**:
   - **environment probes** per area, for metallic surfaces;
   - **screen-space reflections (SSR)** for wet floors, polished floors, puddles;
   - **planar reflections** for water.
   Roughness controls reflection sharpness.
6. **Transparent pass (forward)**: GPU particles, effects, smoke.
7. **HDR post-processing**, driven by [volumes](volumes.md): physically based bloom, exposure, tonemapping,
   color grading (LUT), vignette, film grain, chromatic aberration, distortion.
8. Game **UI**.

## GPU device and surface

Implemented ([issue #33](https://github.com/PolyFacto/Fresnel/issues/33)). Games never see wgpu: the windowed
runner of `fresnel_platform` owns the `Renderer`, and games describe what to draw through resources.

| Resource | Meaning | Default |
|---|---|---|
| `ClearColor` | The `Color` each frame starts from | Black (also without the resource) |
| `Camera` | What the window shows, and from which angle ([Camera](#camera)) | `Camera::default()` |
| `Assets<Texture>` | The images sprites are cut from, loaded from PNG or `.ftex` files or made in code ([Sprites](#sprites)) | Empty, added by the renderer's systems |
| `Assets<PackedSprite>` | The packed sprites animated sprites play ([Animated sprites](#animated-sprites)) | Empty, added by the renderer's systems |
| `ProjectSettings` | The game's project settings: the renderer reads the sprites' pixels per meter | The default settings (64 pixels per meter) |
| `DebugLines` | Segments drawn over the frame ([Debug lines](#debug-lines)) | None |

`Color` is an opaque linear color (`red`, `green`, `blue`, not sRGB-encoded): the surface encodes it for the
display.

VSync and the frame rate limit are the platform's `FramePacing` resource ([platform.md](platform.md)).

### GPU choice

At startup the renderer lists the GPUs that can present to the window and takes the best kind first (discrete,
integrated, virtual, other, software last), then **Vulkan before DX12**. Each candidate is logged at debug level,
the chosen GPU at info level (name, kind, API, driver). The `FRESNEL_GPU_BACKEND` environment variable (`vulkan` or
`dx12`) restricts the choice to one API. Only the Vulkan and DX12 backends are compiled; DX12 compiles shaders with
FXC, never with a DXC found on the `PATH` ([ADR 0024](../decisions/0024-gpu-device-surface-and-frame-pacing.md)).

The device asks for the WebGPU default limits and block-compressed textures (`TEXTURE_COMPRESSION_BC`, in which
sprites are packed, [ADR 0041](../decisions/0041-gpu-texture-compression.md)): what the minimum target supports
([ADR 0011](../decisions/0011-hardware-targets.md)). A GPU without them stops the renderer at startup with
`Error::MissingFeature`. Features ask for more when they need it. Profiled builds also
ask for timestamp queries when the GPU offers them, to time the render passes ([Profiling](#profiling)).

### Surface

| Setting | Value |
|---|---|
| Format | The first sRGB format the surface offers: shaders write linear colors, the hardware encodes them |
| Present mode | VSync on: `Fifo`. Off: `Immediate`, else `Mailbox`, else `Fifo` |
| Frames in flight | 2 (a third would add a frame of input latency) |

| Event | Behavior |
|---|---|
| Window resized | The surface is configured to the new size |
| Window minimized (size zero) | Nothing is configured nor drawn until it has an area again |
| VSync switched | The surface is configured with the new present mode, logged |
| Surface outdated or suboptimal | Configured again (after presenting, for a suboptimal one) |
| Surface lost | Created again for the same window, then configured |
| No image in time, window occluded | The frame is skipped (`render.skipped_frames`) |
| GPU device lost | `render` returns `Error::DeviceLost`; the window closes and `run` returns the error |

### Frame

`Renderer::render(&world)`: checks the device, acquires the surface's image, writes the camera (its
view-projection matrix and the screen's right and up directions in the world) to a uniform buffer (group 0,
binding 0 of every pass that draws the world), copies the textures that became ready, the frame's sprites and the debug lines
to the GPU, records one pass (`render.main`) clearing the image to `ClearColor`, drawing the sprites then the lines,
then, in profiled builds while it shows, the profiling overlay's pass (`render.overlay`, [Profiling overlay](#profiling-overlay)),
submits, presents. Waiting `async` calls of wgpu (adapter, device) go through an in-house `block_on`
that parks the thread ([ADR 0022](../decisions/0022-math-gpu-uploads-async-helper.md)).

### Profiling

| Name | Kind | Meaning |
|---|---|---|
| `render.acquire` | Zone | Acquiring the frame's image; includes waiting for the display with VSync on |
| `render.submit` | Zone | Recording and submitting the frame's GPU work |
| `render.present` | Zone | Presenting the image |
| `render.sprites.sort` | Zone, in `render.sprites` | Sorting the frame's sprites into draw order |
| `render.sprites.fill` | Zone, in `render.sprites` | Copying them, in draw order, into the list the GPU reads |
| `render.skipped_frames` | Counter | Frames skipped for want of an image |
| `render.sprites` | Counter | Sprites drawn in the frame |
| `render.draw_calls` | Counter | Draw calls of the frame: one per batch of sprites, one for the debug lines, one for the profiling overlay |
| `render.debug_lines` | Counter | Debug line segments drawn in the frame |
| `render.main` | GPU zone | Time the GPU spent in the frame's pass, measured a few frames late |
| `render.overlay` | Zone, GPU zone | The profiling overlay, while it shows: recording a frame's profile and laying the overlay out (CPU), drawing it (GPU) |
| `render.gpu_frame_ns` | Counter | GPU time of the latest measured frame, from the start of its first pass to the end of its last |

The presentation systems (`assets.scenes`, `assets.spawn_scenes`, `render.packed_sprites`, `render.sprite_sheets`,
`render.textures`, `render.animate`, `render.sprites`) and their stage `render.prepare` are zones of the
presentation schedule too ([ecs.md](ecs.md#profiling)).

GPU zones are timed with timestamp queries around each pass, read back a few frames later without waiting, on
GPUs that support them ([profiling.md](profiling.md#gpu-timings), [ADR 0029](../decisions/0029-gpu-pass-timings.md)).
Each new pass of the pipeline asks the timer for its timestamps (`GpuTimer::pass`) and becomes a GPU zone.

### Sprites

Implemented ([issue #35](https://github.com/PolyFacto/Fresnel/issues/35),
[ADR 0026](../decisions/0026-sprite-renderer.md)). An entity with a `Position` (`fresnel_app`,
[app.md](app.md#positions-and-interpolation)) and a `Sprite` is drawn: an image of the world facing the camera.

```rust
let mut textures = Assets::<Texture>::new();
let creatures = textures.load(&content, &VirtualPath::new("sprites/creatures.png")?);
app.world_mut().insert_resource(content);
app.world_mut().insert_resource(textures);
app.world_mut().spawn((
    Position::new(Vec3::new(2.0, 3.0, 0.0)),
    Sprite { region: cell_of(kind), ..Sprite::new(creatures, Vec2::splat(0.6)) },
));
```

| `Sprite` field | Meaning | `Sprite::new(texture, size)` |
|---|---|---|
| `texture` | The `Handle<Texture>` the image is cut from | (given) |
| `region` | The `TextureRegion` drawn: `min` and `max` corners, fractions of the texture from its top-left corner | `TextureRegion::WHOLE` |
| `size` | Width (across the screen) and height (up the screen), meters, whatever the camera's angle | (given) |
| `anchor` | The point of the image at the entity's position, fractions of the size from its bottom-left corner | `Sprite::BOTTOM_CENTER` (0.5, 0): a character's feet |
| `tint` | Multiplies the image's colors | `Color::WHITE` |

**Textures** are assets ([assets.md](assets.md#loading), [ADR 0034](../decisions/0034-asset-loading.md)): colors
sRGB-encoded as image files store them, alpha not premultiplied, 1 to 8192 pixels a side (`Error::TextureSize`
otherwise), in the `Assets<Texture>` resource, named by `Handle<Texture>`. The file's first bytes tell its kind.

- **From PNG files**: `Assets::load` reads and decodes them in the background
  ([ADR 0032](../decisions/0032-image-decoding-file-watching-texture-compression.md)). Every color type and bit
  depth becomes RGBA: palettes and grey are expanded, a missing alpha is opaque, 16-bit channels keep their high
  byte. Colors are read as sRGB, the color space of image files and of Blender's color exports. The size is checked
  before the pixels are decoded. A file that is no valid PNG fails with `Error::Image`.
- **From `.ftex` files**, the pages of packed sprites ([ADR 0041](../decisions/0041-gpu-texture-compression.md)):
  their pixels go to the GPU as they are, block-compressed (BC7, BC4) or not (RG8), without decoding. An invalid
  file fails with `Error::Image`, naming the `GpuImageProblem`.
- **In code**: `Texture::from_fn(width, height, |x, y| [r, g, b, a])`, then `Assets::add`.

The presentation system `render.textures` (`update_assets::<Texture>`) collects the textures loaded in the
background each frame; the renderer copies each texture that became ready to the GPU before drawing. **While a
texture loads, its sprites are not drawn. Once it failed, they show a magenta and black checkerboard** (64 px,
8 px squares, sampled without blending so the squares stay sharp): missing art shows at once. Sampling blends the
four nearest pixels and stretches the edges: the colors of fully transparent pixels show at the edges of what
they surround, so give them the color of the edge.

**Hot reload** (`dev` feature, [assets.md](assets.md#hot-reload)): a texture whose file changes is copied again to
the GPU, into a new texture under the same handle, once reloaded: its sprites show the new image from the next
frame, whatever its new size. A failed reload leaves the previous image; a texture that had failed replaces the
checkerboard.

**Each frame**, the presentation system `render.sprites` (stage `render.prepare`, added by the windowed runner
after the game's stages) prepares the sprites on every core, then the renderer copies them to the GPU and draws
them:

1. **Gather** (`par_map_into`): each sprite at its interpolated position, `previous + (current - previous) ×
   interpolation`: motion is smooth at any frame rate, a tick behind the simulation at most.
2. **Sort** (`JobSystem::parallel_sort`) into draw order: the farthest first along the view (the anchor's
   depth), so that nearer sprites cover farther ones; at equal depth by texture, then by entity, so that the
   order of equals never changes between frames (a top-down view puts everything on the ground at one depth).
3. **Fill** (`parallel_for_mut`) the list the GPU reads, in that order: one 56-byte instance per sprite.
4. **Batch**: consecutive sprites sharing a texture make one draw call of instanced quads.

Draw calls therefore depend on how textures alternate along the depth order: a texture whose sprites are
interleaved in depth with another's costs a draw call per run. Atlases keep it low (the sprite demo: 5,000
creatures on one atlas among 16 pillars of another texture, 16 draw calls). With the G-buffer's per-pixel depth
(M4), opaque sprites need no sorting and draw calls become one per texture.

The buffers (gathered sprites, order, instances, batches, the GPU's instance buffer) are kept from frame to
frame: once they fit the busiest frame, nothing is allocated. The instance buffer starts at 1,024 sprites and
doubles when outgrown; beyond the GPU's largest buffer (256 MiB at the minimum limits, about 4.8 million
sprites), the nearest sprites are left out with a warning. A sprite whose texture handle came from another
`Assets<Texture>` resource is not drawn, with a warning.

Sprites are blended over what is behind them (alpha), without depth test: the G-buffer pass of M4 will draw
opaque sprites with an alpha test and per-pixel depth.

Cost of the preparation: [performance.md](../performance.md#sprite-preparation).

### Animated sprites

Implemented ([issue #60](https://github.com/PolyFacto/Fresnel/issues/60),
[ADR 0039](../decisions/0039-animated-sprites.md)). An entity with a `Position` and an `AnimatedSprite` is drawn
from a sprite rendered in Blender and packed into atlases ([asset-pipeline.md](../asset-pipeline.md#packed-sprites)):
the frame of its animation at its time, from the rendered direction nearest the one it faces.

```rust
let mut sprites = Assets::<PackedSprite>::new();
let hero = sprites.load(&content, &VirtualPath::new("sprites/hero/sprite.ron")?);
world.insert_resource(sprites);
world.insert_resource(content);
world.insert_resource(ProjectSettings::load("project.ron")?);   // the sprites' pixels per meter
world.spawn((Position::new(at), AnimatedSprite::new(hero, "idle")));

// Later, in a presentation system, as the character moves:
sprite.play("walk");    // from its start, unless it is playing already
sprite.face(stride);    // a direction of the ground
```

| `AnimatedSprite` field | Meaning | `AnimatedSprite::new(sprite, animation)` |
|---|---|---|
| `sprite` | The `Handle<PackedSprite>`, loaded from its description, `sprite.ron` | (given) |
| `animation` | The name of the animation played (Blender's action) | (given) |
| `time_secs` | Seconds since the animation started: the renderer advances it each frame, looping | 0 |
| `heading` | The direction the entity faces, radians, like the camera's yaw: 0 faces +Y, π/2 faces +X | 0 |
| `tint` | Multiplies the image's colors | `Color::WHITE` |

Scene files write `Sprite` and `AnimatedSprite` with assets by path and the heading in degrees
([scenes.md](scenes.md#the-engines-components)).

- **Loading**: `Assets<PackedSprite>` reads and checks the description in the background
  ([assets.md](assets.md#loading)); once it is ready, the presentation system `render.sprite_sheets` loads the
  albedo of its pages (`albedo_<page>.ftex`, next to the description, BC7) as textures, and turns each frame into
  the sprite it shows, once: its region of the page, its size (pixels ÷ the project's `pixels_per_meter`), its
  anchor. The other layers (normals, depth, ORM, emission) are loaded with the G-buffer (M4), in the formats they
  were packed in ([asset-pipeline.md](../asset-pipeline.md#gpu-compression)).
- **Time**: the presentation system `render.animate` advances `time_secs` by the frame's duration, on every
  core, looping over the animation: animations play smoothly at any frame rate. Every animation loops.
- **Frame and direction**: the frame shown is `⌊time × frames per second⌋`, wrapped over the animation's frames;
  the direction is the nearest of the `N` rendered, direction `d` facing `d × 360° / N`. Sprites are rendered at the
  project's camera angle, so the heading is taken in the world: it is the heading relative to the camera, as long
  as the camera keeps the project's angle (the only one the sprites are right at).
- **Drawing**: `render.sprites` gathers animated sprites with the others, as the `Sprite` of their frame, tinted:
  they are sorted, batched and interpolated the same way ([Sprites](#sprites)). The anchor (a character's feet,
  the model's origin in Blender) stands on the entity's position. Frames where nothing shows are left out.
- **Mistakes**: a description that fails its checks fails to load, with the problem logged, and its sprites are
  not drawn; while it or its pages load, nothing is drawn; a page that failed shows the checkerboard; an
  animation the sprite lacks is reported (at most every 5 s: `` `sprites/hero/sprite.ron` has no animation `fly`:
  playing `idle` ``) and its first animation plays. A packed sprite added in code has no pages: it is not drawn,
  with a warning.
- **Hot reload** (`dev` feature): a re-exported sprite reloads its description and its pages, under the same
  handles: every entity showing it changes in the next frames. A page added by the new description is loaded.
- **Static sprites**: a model without animation (a pillar, a crate) is rendered as one animation of one frame,
  `PackedSprite::STATIC_ANIMATION`, and drawn the same way: `AnimatedSprite::new(pillar,
  PackedSprite::STATIC_ANIMATION)`, its heading choosing the direction it is seen from.

Cost: [performance.md](../performance.md#animated-sprites).

### Profiling overlay

With the `profiling` feature, the renderer draws the profiling overlay over the frame while it shows: F3 in the
windowed runner ([profiling.md](profiling.md#overlay), [ADR 0031](../decisions/0031-profiling-overlay.md)).

| `Renderer` method | Called by the runner |
|---|---|
| `toggle_profiling_overlay()` | When F3 is pressed |
| `record_frame_profile(profile, frame)` | After collecting each frame's profile, with the frame's duration |

- **Font**: printable ASCII, 5×7 pixels and a descender row, embedded (`profiling_overlay/font.rs`), in a 96×63
  atlas with a solid and a translucent cell for rectangles and the panel.
- **Drawing**: quads in the window's pixels, from its top-left corner, through the sprite pipeline and a second
  view (`GpuView::screen`), in one instanced draw call, in its own pass (`render.overlay`) loading the frame's
  image. The atlas is sampled at the nearest pixel and drawn at a whole number of window pixels per font pixel.
- **Buffers**: the quads (a few thousand) go to a growing vertex buffer kept from frame to frame, like the sprites.

### Debug lines

The `DebugLines` resource holds segments of the world (`push(start, end, color)`), drawn every frame until
`clear`ed: a system drawing moving things clears them first. They are one pixel wide whatever the zoom, flat
colored, and drawn over everything (no depth test). Uses: grids and axes in demos, physics shapes, editor gizmos.

The segments go to a GPU vertex buffer each frame (24 bytes per end). It starts at 2048 ends and doubles when
the segments outgrow it; beyond the GPU's largest buffer (256 MiB at the minimum limits, about 5 million
segments), the last segments are left out with a warning. Sprites and lines share this growing buffer
(`frame_buffer.rs`).

### Shaders

WGSL ([ADR 0025](../decisions/0025-wgsl-shaders.md)), in `crates/fresnel_render/src/shaders/`, embedded in the
binary. Each one has a unit test validating it with naga, so a broken shader fails CI without a GPU. Shaders
that draw the world start with `view.wgsl`, the declaration of the camera's uniform, joined at compile time
(`with_view!`).

| Shader | Draws |
|---|---|
| `view.wgsl` | Nothing: the camera's uniform (`View`), shared |
| `sprites.wgsl` | Sprites: instanced quads facing the camera, textured, tinted, alpha blended |
| `debug_lines.wgsl` | `DebugLines`: segments through the camera, flat colored |

### Verification

Unit tests cover the GPU ranking, the conversion of GPU timestamps into GPU zones, the profiling overlay (the font:
a glyph of its own for every printable character, drawn from the top left, `?` for the others; text placement and
scale per window height; the history's current, average and worst times and frames per second; the CPU time
without waits, from real profiles; averages per frame since the last refresh and the costliest zones first; the
graph's steps; the panel holding everything; the window-pixel view), the backend variable, the present mode and format choices, `block_on`, the
shaders' validity, the sprites' preparation (draw order from the farthest to the nearest, batches as runs of a
texture, grouping by texture at equal depth, the order of equals kept when the world changes, 5,000 sprites on
four workers sorted and whole, interpolation between ticks, what reaches the GPU, sprites without a position left
out), animated sprites (the frame following the time and looping, before the start too; the direction nearest
the heading, whatever the turns; a frame's region, size and anchor; empty frames and frames without a page left
out; playing, facing and looping; and from files on disk: a packed sprite drawn on its anchor with its page, the
frame and direction following time and heading, a missing animation playing the first, a failed description
drawing nothing, a re-exported description showing its new frames), textures (pixel order, sizes; PNG decoding of every color type, 16-bit channels, palettes with
transparency, images too large, invalid and truncated files), the growing buffer's limits, and the camera: the target exactly at the center under every
angle and window shape, panning by fractions of a pixel, the presets' properties (2:1 squares in dimetric, equal axes in true
isometric, axis directions in top-down and side views), the round trips screen →
ground → screen and ground → screen → ground under every angle and window shape (16:9, 16:10, 21:9, 4:3, a
narrow strip), the 16:9 area always visible, the same world at every resolution, zoom, and the project's angle
(the default camera is the default project's, 2:1 dimetric). CI runners have no
GPU: the demos cover the rest, on Windows through Vulkan and DX12, and on Linux through Vulkan.

- `cargo run -p fresnel_platform --example window`: device, surface, VSync, resizing.
- `cargo run -p fresnel_platform --example sprites --features profiling --release [-- <creatures> [<max FPS>]]`:
  5,000 creatures (by default) wandering an arena among 16 stone pillars, the camera drifting slowly around it;
  logs the frames per second, sprites, draw calls, the main thread's CPU zones and the GPU passes every 2 s. Its
  textures are PNG files of `examples/sprites/content`, loaded in the background (the log sums up how long it
  took); the four signposts at the arena's corners name a missing image on purpose and must show the magenta and
  black checkerboard, with an error logged. With `--features profiling,dev`, images reload while it runs: a saved
  `pillar.png` changes the pillars, a `signpost.png` copied next to it replaces the checkerboard, and an invalid
  file logs an error and leaves the previous image. Motion must be smooth at any frame rate (try a
  limit of 30, 144, and above the display's refresh rate), nearer sprites must cover farther ones, and the
  pillars must not shimmer as the camera drifts. The camera's angle comes from `examples/sprites/project.ron`
  (shared with `sprite_stress`): a `camera_elevation_deg` of 60 shows the arena steeply from above, a misspelled
  setting stops the demo with the file and line.
- `cargo run -p fresnel_platform --example sprite_stress --features profiling --release [-- <enemies>] [--measure]`:
  the horde of the simulation's stress scene (10,000 enemies by default) drawn as sprites, VSync off. Keys 1 to 5
  replace it with 1,000 to 200,000 enemies, V switches VSync, C switches the camera between the whole arena and
  close behind the hero, M (or `--measure`) measures 10,000, 50,000 and 100,000 enemies and logs the figures (M
  again only logs where the series stands)
  ([performance.md](../performance.md#sprite-stress-demo)). The horde must move smoothly close behind the hero at
  any frame rate, and the hero's aura must clear the enemies it touches.
- Profiling overlay: any of these demos with `--features profiling`, then F3. The panel must be sharp and readable
  at 1280×800 and in fullscreen at every resolution (4K included), its graph must move every frame and its figures
  twice per second; F3 again hides it.
- `cargo run -p fresnel_platform --example animated_sprite --features dev [-- <content directory>]`: the test
  model of the Blender render script ([asset-pipeline.md](../asset-pipeline.md#rendering-sprites-from-blender))
  walking under the player's control (W A S D, Z Q S D, the arrows, the left stick), among eight idle copies in a
  ring, each facing one of the rendered directions. Render and pack the model first, from the workspace's root
  (commands at the top of `examples/animated_sprite/main.rs`): it is read from `target/animated_sprite/content`.
  The model must walk while a direction is held and stand idle otherwise, facing where it walks in all eight
  directions; going round the ring, the copies must turn one step at a time; rendering and packing the model
  again while the demo runs must change every copy on screen.
- `cargo run -p fresnel_platform --example test_scene --features dev [-- <content directory>]`: the props of the
  test scene ([asset-pipeline.md](../asset-pipeline.md#the-test-scene)) set out as a small hall, unlit: a 12 m
  floor of 36 ground tiles, four pillars, two braziers, the metal ball, barrels turned to several directions. Build,
  render and pack them first (commands at the top of `examples/test_scene/main.rs`): they are read from
  `target/test_scene/content`. The floor must show no seam between its tiles, and every prop must stand on it
  whole; rendering and packing a prop again while the demo runs must change it on screen.
- `cargo run -p fresnel_platform --example camera`: a 20 m ground grid, the axes (X red, Y green, Z blue) and a
  one-meter cube under each preset angle in turn (8 s each), with a yellow cross on the point under the cursor,
  which is also logged. The cross must stay exactly under the cursor at every angle and window size.

### Limits

- Sprites have no mipmaps: zoomed far out, their textures alias. They come with the asset pipeline (M3).
- Draw calls follow the runs of a texture along the depth order, until per-pixel depth (M4).
- Until per-pixel depth (M4, [issue #76](https://github.com/PolyFacto/Fresnel/issues/76)), a flat sprite drawn by
  its anchor's depth, such as a floor tile, covers the foot of a prop standing on it farther from the camera than
  that anchor: the test scene's props stand on the near half of their tiles.
- The camera does not keep what stands still on the same pixels: fine for pre-rendered art, not for pixel art,
  which would need the view snapped to whole pixels and the final image shifted by the remaining fraction
  ([ADR 0030](../decisions/0030-smooth-camera-motion.md)).
- Debug lines are not hidden by what stands in front of them, and have no thickness.
- Animated sprites: animations always loop, without events or blending; names are `&'static str`, known when the
  game is built; a camera turning around the scene would need the yaw the sprites were rendered at. Re-exporting a
  sprite may show a frame or two of its new description over its previous atlas, while the atlas decodes
  (development builds only).

## Quality scaling

Per [ADR 0011](../decisions/0011-hardware-targets.md): every costly stage above has a scalable path, exposed through
presets (Low / Medium / High / Ultra) and per-effect options. Low targets GTX 1050 Ti-class GPUs and the Steam Deck
at 60 FPS; Ultra carries the full visual ambition. Each rendering milestone includes its Low-tier implementation.

## Rendering milestones (indicative order)

1. Window, wgpu, plain sprites
2. G-buffer + direct PBR lighting + light culling
3. Bloom + tonemapping + basic post-processing
4. Shadows
5. GPU particles
6. Reflections
7. Radiance cascades
