# Rendering architecture

> Crate `fresnel_render`. See also: [ADR 0002 (wgpu)](../decisions/0002-wgpu.md), [ADR 0004 (pre-rendered 2.5D)](../decisions/0004-pre-rendered-2-5d-sprites.md),
> [ADR 0005 (deferred + PBR)](../decisions/0005-deferred-pbr.md), [ADR 0024 (GPU device and surface)](../decisions/0024-gpu-device-surface-and-frame-pacing.md),
> [ADR 0025 (WGSL shaders)](../decisions/0025-wgsl-shaders.md).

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
Sprites must be rendered in Blender **at the project's angle**: the render script reads it from the project settings.
Changing the angle mid-project means re-rendering all assets (automated, but costly in time), so each game should
settle its angle early, ideally by prototyping with greybox primitives.

### Camera

Implemented ([issue #34](https://github.com/PolyFacto/Fresnel/issues/34)). The `Camera` resource is what the window
shows; the renderer uses `Camera::default()` when the world lacks it.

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

The device asks for the WebGPU default limits and no optional feature: what the minimum target supports
([ADR 0011](../decisions/0011-hardware-targets.md)). Features ask for more when they need it.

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

`Renderer::render(&world)`: checks the device, acquires the surface's image, writes the camera's
view-projection matrix to a uniform buffer (group 0, binding 0 of every pass that draws the world) and copies the
debug lines to the GPU, records one pass clearing the image to `ClearColor` and drawing the lines, submits,
presents. Waiting `async` calls of wgpu (adapter, device) go through an in-house `block_on`
that parks the thread ([ADR 0022](../decisions/0022-math-gpu-uploads-async-helper.md)).

### Profiling

| Name | Kind | Meaning |
|---|---|---|
| `render.acquire` | Zone | Acquiring the frame's image; includes waiting for the display with VSync on |
| `render.submit` | Zone | Recording and submitting the frame's GPU work |
| `render.present` | Zone | Presenting the image |
| `render.skipped_frames` | Counter | Frames skipped for want of an image |
| `render.debug_lines` | Counter | Debug line segments drawn in the frame |

GPU timings per pass come with [issue #38](https://github.com/PolyFacto/Fresnel/issues/38).

### Debug lines

The `DebugLines` resource holds segments of the world (`push(start, end, color)`), drawn every frame until
`clear`ed: a system drawing moving things clears them first. They are one pixel wide whatever the zoom, flat
colored, and drawn over everything (no depth test). Uses: grids and axes in demos, physics shapes, editor gizmos.

The segments go to a GPU vertex buffer each frame (24 bytes per end). It starts at 2048 ends and doubles when
the segments outgrow it; beyond the GPU's largest buffer (256 MiB at the minimum limits, about 5 million
segments), the last segments are left out with a warning.

### Shaders

WGSL ([ADR 0025](../decisions/0025-wgsl-shaders.md)), in `crates/fresnel_render/src/shaders/`, embedded in the
binary. Each one has a unit test validating it with naga, so a broken shader fails CI without a GPU.

| Shader | Draws |
|---|---|
| `debug_lines.wgsl` | `DebugLines`: segments through the camera, flat colored |

### Verification

Unit tests cover the GPU ranking, the backend variable, the present mode and format choices, `block_on`, the
shaders' validity, and the camera: the presets' properties (2:1 squares in dimetric, equal axes in true
isometric, axis directions in top-down and side views), the target at the center, the round trips screen →
ground → screen and ground → screen → ground under every angle and window shape (16:9, 16:10, 21:9, 4:3, a
narrow strip), the 16:9 area always visible, the same world at every resolution, and zoom. CI runners have no
GPU: the demos cover the rest, on Windows through Vulkan and DX12, and on Linux through Vulkan.

- `cargo run -p fresnel_platform --example window`: device, surface, VSync, resizing.
- `cargo run -p fresnel_platform --example camera`: a 20 m ground grid, the axes (X red, Y green, Z blue) and a
  one-meter cube under each preset angle in turn (8 s each), with a yellow cross on the point under the cursor,
  which is also logged. The cross must stay exactly under the cursor at every angle and window size.

### Limits

- The camera does not snap to whole pixels yet: sprites would shimmer when it moves. Comes with the sprite
  renderer ([issue #35](https://github.com/PolyFacto/Fresnel/issues/35)).
- The camera angle is set by the game's code until project settings exist (editor, M6).
- Debug lines are not hidden by what stands in front of them, and have no thickness.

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
