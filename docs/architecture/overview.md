# Architecture overview

> Living document. Structural choices are justified in [`../decisions/`](../decisions/README.md).

## Principles

1. **3D world, 2.5D rendering.** The world uses 3D coordinates (X, Y on the ground, Z up). Isometric is a
   **camera projection**, not a constraint of the world: top-down or side views remain possible.
2. **Data-oriented.** Contiguous data, batch processing, parallel by default.
3. **In-house core**, external crates at the edges (see the dependency policy).
4. **The game drives the engine**: no feature without a concrete need.
5. **Rust for the core and performance, Luau for gameplay** (see [scripting.md](scripting.md)).
6. **Simulation separated from presentation.** The game simulation runs at a fixed timestep and can run headless
   (dedicated server), without rendering, audio or input ([ADR 0012](../decisions/0012-multiplayer-ready-architecture.md),
   [app.md](app.md)).
7. **Data-driven content**, loaded through a layered virtual file system that mods can extend ([ADR 0013](../decisions/0013-modding-support.md),
   [assets.md](assets.md)).
8. **No hard-coded user-facing text**: everything goes through localized string tables ([ADR 0014](../decisions/0014-localization.md)).
9. **Measured, not assumed**: every system ships with its profiling zones and counters ([ADR 0015](../decisions/0015-profiling-and-metrics.md)).

## Crate layout (proposal)

| Crate | Role |
|---|---|
| `fresnel_core` | Math (`glam`, re-exported as `fresnel_core::math`), base types, seeded random numbers, logging, profiling, allocators |
| `fresnel_jobs` | Job system (work-stealing thread pool, task graph) |
| `fresnel_ecs` | Archetype-based ECS |
| `fresnel_app` | Application loop: fixed-timestep simulation, presentation once per frame, headless runs, input commands, random streams |
| `fresnel_platform` | Window and its events (on top of `winit`), windowed runner driving the app once per displayed frame and owning the window's renderer, frame pacing; later time and file system |
| `fresnel_input` | The player's buttons as actions through rebindable bindings, each press seen once by the ticks and once by the frames: keyboard, mouse, and gamepads (through `gilrs` in development builds, Steam Input later) |
| `fresnel_render` | Rendering layer on top of wgpu: GPU choice, the window's surface, G-buffer, lighting, post-processing; knows neither `winit` nor the platform |
| `fresnel_physics` | Collisions and dynamics: the crowds' spatial grid, the static world baked from placed pieces and its queries, the rolling ball, trigger zones; on top of `fresnel_app`, whose positions it reads |
| `fresnel_volumes` | Generic volume system: shapes placed as components, their weights at the camera's focus each frame, which post-processing, fog and audio blend ([volumes.md](volumes.md), [ADR 0080](../decisions/0080-volumes-and-post-processing.md)); on `fresnel_app`, `fresnel_assets` and `fresnel_script`, never on `fresnel_render`, which adds it to every game with the camera's target |
| `fresnel_assets` | Layered virtual file system (mods), loading, atlases, hot reload, scenes |
| `fresnel_net` | Transport abstraction, replication (later, see ADR 0012) |
| `fresnel_loc` | String tables, language selection |
| `fresnel_audio` | Device output (`cpal`), in-house mixer with buses defined as data, voices by priority, sounds decoded ahead or streamed (`lewton`, in-house WAV); spatial audio next |
| `fresnel_script` | Luau scripts from the content, run in sandboxed VMs (`mlua`), one at each tick of the simulation, one each frame for the presentation, reloaded while the game runs; the script API, whose components the crates owning them expose (`fresnel_physics`, `fresnel_render` depend on it) |
| `fresnel_ui` | Game UI (in-house), Unicode text shaping and rendering |
| `fresnel_steam` | Steamworks integration |
| `fresnel_editor` | Editor (egui), a library each game runs from an editor binary of its own, never shipped ([ADR 0065](../decisions/0065-editor-architecture.md), [editor.md](../editor.md)) |
| `fresnel_tools` | Command-line tools: sprites rendered from Blender models, atlas packing, asset cooking |

All crates live in `crates/<name>/` inside a single Cargo workspace. The root `Cargo.toml` owns the shared package
metadata (one version for the whole engine), the `[workspace.dependencies]` list and the lint configuration that
enforces the [coding conventions](../process/coding-conventions.md); every member crate opts in with
`[lints] workspace = true`. The toolchain version is pinned in `rust-toolchain.toml`.

The exact split will be adjusted during the first implementation. Hard rule: the simulation crates must never depend
on `fresnel_render`, `fresnel_volumes`, `fresnel_audio`, `fresnel_ui` or `fresnel_editor`, so that a headless server
can be built.

## Application loop

- An `App` owns the world, a **simulation** schedule run at a fixed timestep (60 Hz by default, counted in
  integers, at most 8 ticks per frame), and a **presentation** schedule run once per frame with an
  interpolation factor.
- Headless runs execute the simulation alone. Input reaches it as commands, sent by an **input** schedule run
  before each tick of a frame, which reads the player's actions ([input.md](input.md)); randomness comes from
  seeded, named streams.
- `fresnel_platform` drives it in a window: one frame per displayed frame, with its measured duration
  ([platform.md](platform.md), [ADR 0023](../decisions/0023-window-and-windowed-runner.md)).
- Details: [app.md](app.md), [ADR 0019](../decisions/0019-main-loop.md).

## ECS (in-house)

- **Archetype storage**: each component combination has its own table; each component is a contiguous column in it.
- **Entities**: index + generation (detects stale references).
- Typed **queries** over components, linear iteration over columns.
- **Systems** are functions whose parameters declare their read/write access, so the schedule parallelizes them
  automatically on the job system, in an order that never depends on the threads.
- Reference performance target: **thousands of active enemies** at 60 FPS or more.
- Details: [ecs.md](ecs.md), [ADR 0007](../decisions/0007-in-house-archetype-ecs.md),
  [ADR 0018](../decisions/0018-system-scheduling.md).

## Job system (in-house)

- Thread pool, one thread per logical CPU, with lock-free **work stealing**.
- Scoped jobs borrowing the caller's data (`join`, `parallel_for`, `scope`), task graphs with dependencies,
  built once and run every frame, and detached jobs running in the background (`spawn`, asset loading).
- Used by the ECS, physics, render preparation and asset loading.
- Details: [jobs.md](jobs.md), [ADR 0017](../decisions/0017-job-system.md).

## Physics (in-house)

Initial scope, suited to 2.5D:
- **collisions v1, shaped by the first game (a mini golf)**: a rolling 3D sphere against static triangles exported
  from Blender, deterministic on every machine ([ADR 0056](../decisions/0056-collisions-v1-rolling-sphere-and-blender-collision.md));
- ground-plane collisions (circles, capsules, boxes, polygons) taking height into account, with the game that
  needs them;
- **spatial grid broadphase**, built for thousands of entities: implemented, rebuilt in parallel every tick with a
  result independent of the threads;
- simple response (separation, sliding); rigid-body dynamics only if a game needs it.

To be refined with the first game. Details: [physics.md](physics.md),
[ADR 0021](../decisions/0021-physics-crate-and-parallel-spatial-grid.md).
