# Rendering architecture

> See also: [ADR 0004 (pre-rendered 2.5D)](../decisions/0004-pre-rendered-2-5d-sprites.md), [ADR 0005 (deferred + PBR)](../decisions/0005-deferred-pbr.md).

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
