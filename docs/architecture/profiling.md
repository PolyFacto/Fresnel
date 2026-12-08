# Profiling

> Living document. CPU zones and counters implemented in `fresnel_core::profile`
> ([issue #6](https://github.com/PolyFacto/Fresnel/issues/6)), following [ADR 0015](../decisions/0015-profiling-and-metrics.md).

## Goals

- Every engine system measures its CPU time and exposes its counters from the day it is written.
- One per-frame data structure feeds every tool: the in-game overlay (M2), the editor profiler panel (M6) and
  captures to file.
- Instrumentation costs nothing in builds without profiling, so engine code can be instrumented freely.

## Usage

| Macro | Use |
|---|---|
| `profile_scope!("area.what")` | Times the rest of the enclosing block as a zone |
| `profile_count!("area.what", amount)` | Adds to a per-frame counter (draw calls issued, jobs run) |
| `profile_set!("area.what", value)` | Sets a per-frame counter (live entities, active lights) |

Names are `&'static str`, by convention `area.what` (e.g. `ecs.update`, `render.draw_calls`). Counter values are
`u64`.

The main loop calls `profile::collect_frame(&mut frame)` once per frame, with a `FrameProfile` it keeps across
frames. The profile then holds:

- per thread (in the order threads first recorded a zone): its label (name, or id when unnamed) and its zones in
  start order, each followed by its children, so the list reads as a tree (`depth` 0 for roots);
- every counter used since startup, sorted by name. Counters restart from zero at each collection: a value set
  with `profile_set!` is set again every frame. Call sites sharing a name are summed.

A zone still open at collection time (spanning the frame boundary) is reported by the frame in which it ends.

## `profiling` feature

Disabled by default. Without it the macros expand to code that type-checks their arguments but never evaluates
them, and the `profile` module does not exist: a build without the feature contains no profiling code.
Development builds of games enable it; CI builds and tests the workspace both with default features and with
`--all-features`.

## How it works

- **Zones**: the guard created by `profile_scope!` reads a timestamp when opened and when dropped, then pushes one
  record into its thread's buffer. Each thread registers its buffer the first time it opens a zone. The buffer
  sits behind its own mutex, also taken by the collector once per frame: uncontended in practice.
- **Collection**: buffers are swapped with the ones the frame profile holds, not copied, so after a few frames
  neither recording nor collection allocates. The buffers of exited threads are dropped after their last
  collection.
- **Timestamps**: zones store raw ticks of the CPU timestamp counter (`rdtsc` on x86_64), converted to
  nanoseconds at collection with a rate measured against the monotonic clock since the first zone. `rdtsc` costs
  about 5 ns where `Instant::now` costs about 30 ns on Windows. It requires an invariant timestamp counter
  (constant rate, synchronized across cores), which every x86_64 CPU of the hardware targets has
  ([ADR 0011](../decisions/0011-hardware-targets.md)). The first zone of the process waits 1 ms so the rate is
  measurable from the first frame on. This is the only `unsafe` code of the profiler.
- **Counters**: each call site owns a static atomic, registered on first use. Updating it is one relaxed atomic
  operation.

## Cost

Measured with `cargo bench -p fresnel_core --bench profile_zone [--features profiling]` (release, Windows desktop,
December 2026). Each case is one frame of 1,000 calls followed by a collection; cost per call in parentheses:

| Case | Profiling enabled | Profiling disabled |
|---|---|---|
| Empty loop (baseline) | 0.5 µs (0.5 ns) | 0.4 µs (0.4 ns) |
| `profile_scope!` | 30 µs (30 ns) | 0.4 µs (baseline) |
| `profile_scope!` with a nested zone | 88 µs (88 ns) | 0.4 µs (baseline) |
| `profile_count!` | 4 µs (4 ns) | 0.4 µs (baseline) |

A frame with a thousand zones spends about 30 µs on profiling: zones belong at the level of systems and jobs,
not of individual entities. The per-thread mutex is the next cost to remove if measurements call for it.

## Demo

`cargo run -p fresnel_core --example profiling_demo --features profiling` simulates three frames on the main thread
and two workers, then prints each frame's zone tree with durations and its counters.

## Not covered yet

- GPU timings per render pass (wgpu timestamp queries): with the renderer (M2).
- Overlay (M2), editor profiler panel (M6), capture to file.
- External timeline profiler (Tracy): not for now ([ADR 0020](../decisions/0020-no-external-timeline-profiler-for-now.md));
  timelines are drawn from the frame profile, as text where Claude reads them.

Job system zones and counters (`jobs.busy`, `jobs.wait`, `jobs.executed`, `jobs.stolen`) are described in
[jobs.md](jobs.md#profiling).
