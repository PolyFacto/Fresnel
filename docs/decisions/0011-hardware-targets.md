# 0011 — Hardware and performance targets

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
The studio wants the widest possible Steam audience without giving up a high-end "wow" rendering on powerful PCs.
The Steam Deck is a major market for indie games and sits roughly at the level of the chosen minimum GPU.

## Decision

### Minimum PC
- **GPU**: GTX 1050 Ti / RX 570 class (Vulkan-capable, 4 GB VRAM), or a recent integrated GPU of similar power.
- At minimum settings, the game must fit within the VRAM of that class (texture budget per quality tier).

### Frame rate
- **60 FPS minimum** on the minimum configuration at the lowest preset.
- **High refresh rate support** (120/144/240 Hz and uncapped), with VSync options and a frame limiter.
- Consequence for the architecture: gameplay simulation runs at a **fixed timestep, decoupled from rendering**,
  with interpolation, so that the game behaves identically at any frame rate.

### Quality scaling
- Player-facing **presets (Low / Medium / High / Ultra)** plus **per-effect options**.
- **Every costly rendering feature ships with a scalable path** (cheaper version or off): global illumination
  (radiance cascades), reflections, shadows, bloom, particles density, post-processing.
- Low is the minimum-spec / Steam Deck tier; Ultra is where the full visual ambition lives.

### Steam Deck: engine-level "Verified" target
The engine provides everything needed for a game to earn the **Steam Deck Verified** badge:
- performance: 60 FPS at 1280×800 on an appropriate preset;
- **multiple aspect ratios** (16:9, 16:10, ultrawide) and **UI scaling** (readable on a 7" screen; Valve's guideline:
  smallest text at least 9 px tall at 1280×800);
- **full controller support** through Steam Input, with correct button glyphs;
- on-screen keyboard for any text input.

Whether a given game **aims for the badge** is decided **per game**, depending on its gameplay
(e.g. a click-heavy management game may not).

## Consequences
- Steam Deck support costs little extra: the minimum PC target already sits at Deck level, and Linux is a target platform.
- Every rendering milestone must include its Low-tier implementation and be measured on min-spec-class hardware.
- UI system (`fresnel_ui`) must handle scaling and aspect ratios from day one.
- Performance benchmarks become part of the quality checks as soon as rendering exists.
