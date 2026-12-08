# 0004 — 2.5D through enriched pre-rendered sprites

- **Status**: Accepted
- **Date**: 2026-12-07

## Context
The studio wants an isometric engine with stylish rendering (dynamic lighting, shadows, reflections, GI), in HD
(no pixel art), and games able to display thousands of enemies (Vampire Survivors-likes).

## Decision
Game elements are modeled in 3D in Blender, then **pre-rendered into sprites** from several directions,
**with all their material layers** (albedo, normals, depth, PBR, emission). The engine stays 2D in its geometry
but computes lighting like a 3D engine. The world uses 3D coordinates; isometric is one camera projection among others.

## Consequences
- Thousands of animated entities at minimal cost.
- Per-pixel depth solves isometric sorting and enables real shadows.
- Much simpler engine than a 3D one (no skeletal animation, no runtime model import).
- Fixed camera angle, no free rotation.
- Large image volume: GPU compression and the number of directions per asset are first-class concerns.
- The lighting pipeline is a 3D one: real meshes can plug into it later.

## Rejected alternatives
- **Real 3D with an isometric camera** (Diablo 4, PoE 2): much heavier engine, and thousands of animated 3D enemies
  are a performance challenge. Still possible later on the same lighting pipeline.
- **Classic 2D without material layers**: cannot reach the target look.
