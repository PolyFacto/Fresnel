# 0003 — Dependency policy

- **Status**: Accepted (allowlist to be completed)
- **Date**: 2026-12-07

## Context
Fresnel is a proprietary engine. The studio wants to own the engine core without reinventing what brings nothing to the games.

## Decision
**Built in-house**: ECS, job system, physics, game UI, volume system, rendering pipeline (on top of wgpu),
audio mixing and spatialization, asset formats.

**External crate allowlist**:

| Crate | Use | Scope |
|---|---|---|
| `wgpu` | Graphics API | Engine |
| `winit` | Window, keyboard and mouse events | Engine |
| `egui` + `egui-winit` | Editor interface; drawn by the engine's own painter, not `egui-wgpu` ([ADR 0065](0065-editor-architecture.md)) | Editor only |
| `serde` + `ron` | Serialization; text format for scenes, prefabs, configs ([ADR 0010](0010-scene-format.md)) | Engine, tools |
| `steamworks` | Steam Input, achievements, cloud saves | Engine (Steam builds) |
| `gilrs` | Gamepads outside Steam | **Development builds only** |
| `mlua` (`luau` and `send` features) | Luau VM embedding ([ADR 0009](0009-luau-scripting.md), [ADR 0059](0059-luau-integration.md)) | Engine |
| `glam` (`bytemuck` feature) | Vectors, matrices, quaternions; re-exported as `fresnel_core::math` ([ADR 0022](0022-math-gpu-uploads-async-helper.md)) | Engine |
| `bytemuck` | Typed data viewed as bytes for GPU uploads ([ADR 0022](0022-math-gpu-uploads-async-helper.md)) | Engine |
| `cpal` | Audio device output (mixing stays in-house) | Engine |
| `lewton` | Ogg Vorbis decoding | Engine |
| `png` | PNG decoding, 8 and 16 bits per channel ([ADR 0032](0032-image-decoding-file-watching-texture-compression.md)) | Engine, tools |
| `notify` | File watching for hot reload ([ADR 0032](0032-image-decoding-file-watching-texture-compression.md)) | **Development builds only** |
| `intel_tex_2` | GPU texture compression: BC7, BC5, BC4 ([ADR 0032](0032-image-decoding-file-watching-texture-compression.md)) | Packing tool only, never in games |
| `criterion` | Benchmark harness ([ADR 0016](0016-benchmark-tooling.md)) | Benchmarks only (dev-dependency) |
| `loom` | Model checking of lock-free code ([ADR 0017](0017-job-system.md)) | Tests only (compiled under `--cfg loom`) |

Any new crate (including dev-dependencies) is **proposed, then approved** before being added.
Candidates under discussion: see [open-questions.md](../open-questions.md).

## Consequences
- Full control over the systems that define the engine.
- More code to write and test: every in-house system must ship with tests and performance measurements.
