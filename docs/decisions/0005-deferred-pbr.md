# 0005 — Deferred rendering + PBR

- **Status**: Accepted
- **Date**: 2026-12-07

## Context
Target games have hundreds of simultaneous light sources (projectiles, spells, embers, torches)
and a dark fantasy mood where materials (metal, leather, wet stone) must react believably.

## Decision
- **Deferred rendering**: sprites fill a G-buffer, then lighting is computed once per pixel, with tiled light culling.
- **PBR** (metallic/roughness model, GGX / Cook-Torrance).
- Transparent elements go through a separate **forward** pass.

## Consequences
- The cost of a light does not depend on the number of objects on screen.
- Materials react correctly under any light, without touching the sprites.
- Natural foundation for SSR, radiance cascades and post-processing.
- Assets must provide all PBR layers (handled by the Blender script).
