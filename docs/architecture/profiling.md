# Profiling

> Living document. CPU zones and counters implemented in `fresnel_core::profile`
> ([issue #6](https://github.com/PolyFacto/Fresnel/issues/6)), following [ADR 0015](../decisions/0015-profiling-and-metrics.md);
> GPU timings per render pass ([issue #38](https://github.com/PolyFacto/Fresnel/issues/38),
> [ADR 0029](../decisions/0029-gpu-pass-timings.md)); in-game overlay
> ([issue #39](https://github.com/PolyFacto/Fresnel/issues/39), [ADR 0031](../decisions/0031-profiling-overlay.md)).

## Goals

- Every engine system measures its CPU time and exposes its counters from the day it is written.
- One per-frame data structure feeds every tool: the in-game overlay (M2), the editor profiler panel (M7) and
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
  with `profile_set!` is set again every frame. Call sites sharing a name are summed;
- the GPU timings of the render passes (`gpu_zones()`), see [GPU timings](#gpu-timings).

`zone_nanos(name)`, on the profile or on one thread's, gives the total time of the zones of that name (a system,
a stage, `app.tick`): what demos and tools report.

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

## GPU timings

With the `profiling` feature, the renderer measures how long the GPU spends in each render pass, on GPUs that
support timestamp queries ([ADR 0029](../decisions/0029-gpu-pass-timings.md)).

| In the frame profile | Meaning |
|---|---|
| `gpu_zones()` | One `GpuZone` per render pass, in the order they ran: `name()`, `start_nanos()` since the frame's first pass started on the GPU, `duration_nanos()` |
| `counter("render.gpu_frame_ns")` | Nanoseconds from the start of the first pass to the end of the last |

| GPU zone | Pass |
|---|---|
| `render.main` | The frame's only pass for now: the sprites, then the debug lines |

- **A few frames late.** The GPU returns its timestamps once it has finished the frame, two or three frames after
  the CPU recorded it; nothing waits for them. Each frame profile holds the latest frame the GPU has measured, again
  if no newer one has arrived. A frame that finds every readback buffer (four) still on its way is not timed.
- **The GPU's own clock.** GPU zones cannot be placed on the CPU zones' timeline: they are their own list, with
  start times counted from the frame's first pass.
- **Around passes only.** Two timestamps per pass, at most 16 passes a frame (later ones are not timed, with a
  warning). What happens inside a pass needs a GPU capture (RenderDoc, PIX).
- **Unsupported GPU.** The device asks for timestamp queries only in profiled builds, and only when the GPU offers
  them. Otherwise the renderer logs once "GPU timings unavailable", `gpu_zones()` stays empty and the counter is
  never set.

Code that reports GPU work of its own calls `profile::record_gpu_zones(&zones)` once per frame: it replaces what was
reported since the previous collection.

## Overlay

In profiled builds, **F3** shows or hides a panel over the window's top-left corner, in every windowed game and
demo, with no code of the game's ([ADR 0031](../decisions/0031-profiling-overlay.md)).

| Part | Shows |
|---|---|
| Table | Current, average and worst over the last 240 frames, in milliseconds: **Frame** (real time between frames, with the frames per second), **CPU** (green), **GPU** (orange; "unavailable" without GPU timings) |
| Graph | The last 240 frames, the newest on the right: a green bar per frame for the CPU, an orange mark for the GPU. Its top (on its right) is the smallest of 1, 2, 5, 10, 20, 50… ms above every time shown; a line marks 16.7 ms (60 FPS) when it fits |
| Rendering | The quality in use, its preset or `Custom` and each effect (`Quality: High (TAA, bloom 1/2, lights 4096/256)`, [rendering.md](rendering.md#quality-presets)) |
| CPU zones | The 8 costliest zones of every thread, by name, in milliseconds per frame; a zone's time includes its children's |
| GPU passes | Each render pass, in milliseconds per frame |
| Counters | Every counter, per frame (18 at most, then how many more) |
| Overlay | Its own cost: its CPU zones and its GPU pass |

- **CPU time** is the main thread's work: its outermost zones, without those that wait for the display
  (`render.acquire`, which holds the VSync wait) and for the frame limiter (`platform.frame_limit`). With VSync on,
  the frame time is the display's refresh whatever the work: the CPU time says how much of it the engine used.
  Work on the job system's workers is in it when the main thread waits for it (`app.frame`).
- **Refresh**: the graph follows every frame; the text shows averages over the frames since its previous refresh,
  twice per second, so it can be read.
- **Cost**: hidden, nothing; shown, its zone `render.overlay` (about 0.05 ms in the sprite demo) and its GPU pass
  `render.overlay` (about 0.01 ms). It starts from no measurement each time it is shown: the graph fills in 4 s.
- **Size**: text in the engine's 5×7 bitmap font, sharp at every resolution: one window pixel per font pixel below
  800 pixels of height, two from 800 (Steam Deck), three at 1440, five at 4K. The panel is translucent.
- **Limits**: ASCII only (other characters show as `?`); zone names longer than 23 characters are cut; zones of
  every thread are summed by name, so `jobs.busy` adds up the time of every worker.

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

`cargo run -p fresnel_platform --example sprites --features profiling --release` shows the overlay on F3 (so does
every windowed demo built with `--features profiling`), and logs, every 2 s, the outermost CPU zones of the main
thread next to the GPU passes:

```
360 FPS, 5016 sprites, 16 draw calls
  CPU, main thread: app.frame 0.284 ms, render.acquire 1.941 ms, render.submit 0.145 ms, render.present 0.084 ms
  GPU: render.main 0.024 ms (frame 0.024 ms)
```

## Not covered yet

- Editor profiler panel (M7), capture to file.
- Overlay panels per area, selectable (ADR 0015); a timeline view.
- External timeline profiler (Tracy): not for now ([ADR 0020](../decisions/0020-no-external-timeline-profiler-for-now.md));
  timelines are drawn from the frame profile, as text where Claude reads them.

Job system zones and counters (`jobs.busy`, `jobs.wait`, `jobs.executed`, `jobs.stolen`) are described in
[jobs.md](jobs.md#profiling).
