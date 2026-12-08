# 0015 — Profiling and in-game metrics

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
The engine has strict performance targets ([ADR 0011](0011-hardware-targets.md)): 60 FPS on GTX 1050 Ti-class GPUs and
the Steam Deck, thousands of entities, hundreds of lights, and possibly online play ([ADR 0012](0012-multiplayer-ready-architecture.md)).
Optimization is impossible without measurement, and the founder must be able to see performance without reading code.

## Decision
Profiling is a **first-class engine feature**, built from the start and extended with each system.

### Instrumentation
- In-house **scoped timing zones** (CPU) with near-zero cost, **compiled out** of release builds unless explicitly enabled.
- **GPU timings per render pass** through wgpu timestamp queries.
- Every engine system exposes its own counters as it is built.

### Metrics
| Area | Metrics |
|---|---|
| Frame | FPS, frame time (CPU and GPU), frame time graph, hitches/spikes |
| CPU | Time per ECS system, job system load per thread, idle time |
| Rendering | Draw calls, sprites drawn, batches, lights (total and per tile), shadow casters, time per pass, resolution scale |
| Memory | RAM, VRAM, texture/atlas memory, asset memory, allocations per frame |
| World | Entity count, archetype count, physics pairs tested |
| Scripting | Luau time per script/system, Luau memory, garbage collection time |
| Audio | Active and culled voices, mixer time |
| Network | Bandwidth in/out, packets per second, RTT, packet loss, jitter, replicated entities, bytes per entity type |

### Tools
- **In-game overlay** (development builds; toggled by a key): live graphs and counters, selectable panels per area.
- **Editor profiler panel**: same data, plus a frame timeline view.
- **Capture to file**: record a session, open it later in the editor (and share it).
- **External profilers**: GPU frame capture tools (RenderDoc, PIX) work without engine dependency.
  Integration with an external timeline profiler (e.g. Tracy): not for now, see [ADR 0020](0020-no-external-timeline-profiler-for-now.md).
- **Player-facing**: an optional FPS counter in release builds.

### Continuous measurement
- Benchmarks in CI with regression detection once systems exist (ECS, rendering scenes, scripting).
- Reference stress scenes (e.g. thousands of enemies and lights) to track performance over time.

## Consequences
- Every new system ships with its counters and, where relevant, a benchmark: part of the definition of done.
- PRs that affect performance include before/after measurements.
- Small, constant engineering cost; huge savings when optimizing.
