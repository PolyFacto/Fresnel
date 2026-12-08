# Rendering architecture

> Crate `fresnel_render`. See also: [ADR 0002 (wgpu)](../decisions/0002-wgpu.md), [ADR 0004 (pre-rendered 2.5D)](../decisions/0004-pre-rendered-2-5d-sprites.md),
> [ADR 0005 (deferred + PBR)](../decisions/0005-deferred-pbr.md), [ADR 0024 (GPU device and surface)](../decisions/0024-gpu-device-surface-and-frame-pacing.md).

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
| `ClearColor` | The color each frame starts from, linear RGB from 0 to 1 | Black (also without the resource) |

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

`Renderer::render(&world)`: checks the device, acquires the surface's image, records a pass clearing it to
`ClearColor`, submits, presents. Waiting `async` calls of wgpu (adapter, device) go through an in-house `block_on`
that parks the thread ([ADR 0022](../decisions/0022-math-gpu-uploads-async-helper.md)).

### Profiling

| Name | Kind | Meaning |
|---|---|---|
| `render.acquire` | Zone | Acquiring the frame's image; includes waiting for the display with VSync on |
| `render.submit` | Zone | Recording and submitting the frame's GPU work |
| `render.present` | Zone | Presenting the image |
| `render.skipped_frames` | Counter | Frames skipped for want of an image |

GPU timings per pass come with [issue #38](https://github.com/PolyFacto/Fresnel/issues/38).

### Verification

Unit tests cover the GPU ranking, the backend variable, the present mode and format choices, and `block_on`. CI
runners have no GPU: the window demo (`cargo run -p fresnel_platform --example window`) covers the rest, on
Windows through Vulkan and DX12, and on Linux through Vulkan.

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
