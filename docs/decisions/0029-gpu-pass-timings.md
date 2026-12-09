# 0029 — GPU pass timings: timestamp queries read back late, in their own list of the frame profile

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
[ADR 0015](0015-profiling-and-metrics.md) plans GPU timings per render pass, through wgpu timestamp queries, in the
same frame profile as the CPU zones ([issue #38](https://github.com/PolyFacto/Fresnel/issues/38)). Four constraints
come with them:

- **The GPU answers late.** It runs up to two frames behind the CPU (frames in flight, [ADR 0024](0024-gpu-device-surface-and-frame-pacing.md)),
  and its timestamps can only be read once it has finished the frame. Waiting for them would stall the frame being
  measured.
- **The GPU's clock is not the CPU's.** Timestamps count ticks of the GPU's own clock; wgpu offers no reliable way
  to place them on the CPU's timeline.
- **Timestamp queries are an optional GPU feature.** The device asks for none ([ADR 0011](0011-hardware-targets.md)
  minimum targets), and some GPUs or drivers may lack it.
- **Timestamps inside a pass** (between the sprites and the debug lines, say) need further optional features,
  which many GPUs lack; around a pass, the base feature suffices.

## Decision
- **Only with the `profiling` feature.** In a profiled build the device also requests `TIMESTAMP_QUERY` when the GPU
  offers it. Without it, the engine logs once that GPU timings are unavailable and runs as before. Release builds
  request nothing more and contain no timing code (`gpu_timer_disabled.rs` gives the renderer the same calls,
  empty).
- **Around each pass, never inside one.** The GPU writes a timestamp at the start and the end of each pass, up to
  16 passes a frame. Passes are not split to be measured: today's single pass, `render.main` (the sprites then the
  debug lines), is one GPU zone; each pass of the lighting pipeline (M4) will be one.
- **Read back without waiting.** At the end of the frame, the timestamps are copied into one of four readback
  buffers used in turn, mapped by the GPU once it has finished the frame. Each frame polls the device without
  blocking and reads the buffers that are ready. A frame that finds the next buffer still on its way is not timed.
- **Their own list in the frame profile**, not a thread among the CPU's: `FrameProfile::gpu_zones()` gives each pass
  (`GpuZone`: name, start since the frame's first pass started on the GPU, duration). The counter
  `render.gpu_frame_ns` gives the time from the start of the first pass to the end of the last.
- **Each frame reports the latest measured frame**, again if no newer one has arrived, so that an overlay shows no
  gaps. The GPU timings of a frame profile describe a frame drawn two or three frames earlier.

## Consequences
- The founder and Claude see where GPU time goes per pass, on every GPU that supports timestamps (every desktop GPU
  of the hardware targets and the Steam Deck, through Vulkan and DX12), at the cost of a few hundred bytes of
  buffers and two timestamps per pass.
- GPU and CPU times sit side by side but cannot be placed on one timeline: a timeline view (editor, M7) draws the
  GPU on its own row, aligned on nothing but the frame.
- Finer timings inside a pass need a GPU capture (RenderDoc, PIX), which works without the engine.
- A GPU running more than four frames behind leaves frames untimed: the profile then keeps showing the latest
  measurement.
- The CI runners have no GPU: the conversion of timestamps is unit tested, the measurement itself is checked with
  the sprite demo.

## Rejected alternatives
- **Waiting for the timestamps at the end of each frame**: exact and immediate, but the CPU would wait for the GPU
  every frame, which changes the frame rate being measured.
- **The GPU as one more thread of the frame profile**: every tool reading the threads would get a free row, but
  also start times on another clock, silently wrong in timelines and per-thread busy times.
- **Converting GPU times onto the CPU's clock**: needs a correlation of the two clocks that wgpu does not expose
  reliably across backends; a calibration done by hand would drift.
- **Timestamps inside passes** (`TIMESTAMP_QUERY_INSIDE_PASSES`): finer, but unavailable on many GPUs, so the
  timings would differ from one machine to another.
- **Splitting the main pass to time the sprites and the lines apart**: changes the rendering for the sake of
  measuring it, for a split that the lighting pipeline's passes will give naturally.
