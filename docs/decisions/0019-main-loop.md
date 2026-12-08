# 0019 — Main loop: integer fixed timestep, headless app, typed input and random streams

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
[ADR 0011](0011-hardware-targets.md) requires a simulation at a fixed timestep, decoupled from rendering and
interpolated, so that a game plays the same at 30 or 240 frames per second.
[ADR 0012](0012-multiplayer-ready-architecture.md) requires that simulation to run headless (dedicated server),
to consume timestamped input commands instead of raw input, and to draw its randomness from seeded streams.
[ADR 0018](0018-system-scheduling.md) already makes simulation and presentation two separate schedules. Something
must own the world and both schedules, and decide when each runs.

## Decision
- **A new crate, `fresnel_app`**, on the simulation side: it depends on `fresnel_core`, `fresnel_jobs` and
  `fresnel_ecs`, never on a presentation crate. Its `App` owns the world, the simulation schedule and the
  presentation schedule. The windowed loop (M2) and a server loop drive it; it reads no clock itself.
- **Fixed timestep counted in integers**: real time not simulated yet is kept in units of
  `1 / (tick_rate × 10^9)` second, so a tick is exactly 10^9 units at any rate. One second of frames runs
  exactly `tick_rate` ticks, without drift. The default rate is 60 Hz; each game can change it.
- **Spiral-of-death clamp**: a frame runs at most `max_ticks_per_frame` ticks (default 8, 133 ms of game at
  60 Hz); the due ticks beyond are dropped, counted, and reported in a rate-limited warning. The game slows down
  instead of freezing.
- **A frame** runs the ticks that fall due, then the presentation once, with the interpolation factor (the
  fraction of a tick not simulated yet, in `[0, 1)`) as a resource. **Headless runs** run ticks back to back,
  without presentation.
- **Time as resources**: the simulation reads `SimulationTime` (tick number, fixed step), the presentation reads
  `FrameTime` (interpolation, real frame duration). The app updates them in place, without allocating.
- **Input commands, typed per game**: `InputCommands<C>` is a resource per command type `C`. A command sent
  between ticks is stamped with the next tick and seen by that tick only. Provisional: one local player, until
  input handling (M2) and networking add player identity.
- **Random streams, typed per use**: `RngStream<S>` is a resource per marker type `S`, whose `NAME` (hashed with
  FNV-1a) chooses the stream. Every stream starts from the app's seed. Systems drawing from different streams run
  in parallel; systems sharing one are ordered by the schedule, so the numbers each one gets never depend on the
  threads. The generator, in `fresnel_core`, is **xoshiro256++** seeded through SplitMix64, written in-house
  (no `rand`, [ADR 0003](0003-dependency-policy.md)).

Details: [app.md](../architecture/app.md).

## Consequences
- Same seed and same commands, same game: a test checks it on one and on several workers, and across frame
  rates (with the clamp dropping ticks).
- The interpolation factor is all the engine provides: presentation systems keep the previous state of what they
  draw smoothly (position, rotation) and blend it. Smoothing is their job, not the simulation's.
- A tick rate that does not divide a second (60 Hz) runs ticks of 16.666… ms on average, exactly; the step a
  system reads is the rounded `1 / 60` second, as with any float time step.
- Randomness in parallel loops (one draw per entity across workers) is not covered: a shared stream must be read
  in sequence. A per-entity derivation will come when a game needs it.
- A dedicated server loop, pacing ticks to real time, will reuse `App::frame` without presentation systems; it
  comes with the server.

## Rejected alternatives
- **Accumulating `f64` seconds**: drifts with the frame durations, so two runs of the same frames could disagree
  on when a tick falls due.
- **Catching up every late tick**: after a hitch, frames get longer and longer (spiral of death).
- **One shared random generator resource**: every system drawing from it would conflict with every other, and
  adding a draw in one system would change the numbers of all the others.
- **Stream ids from type names (`std::any::type_name`)**: not guaranteed stable across compiler versions;
  replays would break on a toolchain update.
- **A generic `App<C>` over one command type**: the app would know game types, and games with several kinds of
  commands would need an enum of everything.
- **The loop in `fresnel_platform`**: the server must build without windowing; the platform crate will drive the
  app instead.
