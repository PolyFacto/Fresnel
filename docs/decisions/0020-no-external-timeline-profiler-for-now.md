# 0020 — No external timeline profiler for now

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
[ADR 0015](0015-profiling-and-metrics.md) left the integration of an external timeline profiler (Tracy, through
`tracy-client`) as a candidate pending approval ([issue #21](https://github.com/PolyFacto/Fresnel/issues/21)).
With the job system and the schedule, a timeline across threads would show how work interleaves: the stress scene
(`docs/performance.md`) measures workers busy only 35–44 % of a tick, and a timeline would show them waiting on
the sequential grid rebuild.

A timeline is a tool for a person reading a graphical view while optimizing code. In this studio, the founder
does not write or optimize code, and Claude works from text and data, not from a graphical application. The
engine's own profile (`fresnel_core::profile`) already gives every zone of every thread, with start times and
durations, as data: the demos turn it into text timelines (`schedule_demo`) and per-system tables
(`stress_scene`).

## Decision
**No external timeline profiler for now.** `tracy-client` is not added to the allowlist
([ADR 0003](0003-dependency-policy.md)). Diagnosis goes through the engine's own profile, and the timelines it
needs are drawn from it as text. The tools ADR 0015 plans for people (the in-game overlay, capture to file, the
editor profiler panel) stay in-house.

The question reopens if a scheduling problem cannot be diagnosed with the engine's own data. The zone macros
can then forward to Tracy behind a feature, without changing their call sites.

## Consequences
- No dependency compiling C++ code, no extra build time in CI, no version to keep in step between the client
  crate and the Tracy application.
- No interactive timeline for free: when one is needed, it is drawn from the frame profile, at the cost of a few
  lines of code in the demo that needs it.
- GPU frame captures (RenderDoc, PIX) are unaffected: they need nothing from the engine.

## Rejected alternatives
- **Tracy now, in development builds**: its value comes from a person inspecting the timeline interactively,
  which nobody in the studio does today; the dependency and its maintenance would come first and be used rarely.
