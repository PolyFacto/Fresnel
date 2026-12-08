# 0008 — Platforms: Windows x64 and Linux

- **Status**: Accepted
- **Date**: 2026-12-07

## Context
Target distribution: Steam.

## Decision
Target platforms: **Windows x64** and **Linux** (x64).

## Consequences
- Vulkan (through wgpu) covers both; DX12 available as a fallback on Windows.
- Linux opens the door to the **Steam Deck**, an explicit engine-level target (see [ADR 0011](0011-hardware-targets.md)).
- CI must build and test on both systems.
- macOS and consoles: out of scope for now; the wgpu layer does not rule them out.
