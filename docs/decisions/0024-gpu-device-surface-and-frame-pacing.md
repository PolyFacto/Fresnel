# 0024 — GPU device and surface: Vulkan first, FXC for DX12, runner-owned renderer, frame limiter before the frame

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
M2 (first pixels) needs the GPU behind the Fresnel rendering layer ([ADR 0002](0002-wgpu.md),
[issue #33](https://github.com/PolyFacto/Fresnel/issues/33)): adapter, device, the window's surface, VSync and a
frame limiter ([ADR 0011](0011-hardware-targets.md)). Choices left open:

- **Which graphics API.** wgpu offers Vulkan on Windows and Linux, and DX12 on Windows. The Steam Deck and Linux
  run Vulkan. Games are developed and tested on Windows.
- **Which DX12 shader compiler.** wgpu's default (`Auto`) uses DXC when a `dxcompiler.dll` is on the `PATH`,
  FXC otherwise. On the development machine, the Vulkan SDK's `dxcompiler.dll` is on the `PATH` without the
  `dxil.dll` it needs: wgpu's internal validation shader fails to compile, and opening the GPU through DX12
  fails with "device lost". Players' machines may carry stray copies too.
- **Where the renderer lives**, and how the window reaches it: the surface needs the window's handles; games
  must never see wgpu.
- **Where the frame limiter waits.**

## Decision
- **Graphics API: Vulkan first, DX12 as Windows' fallback.** Among the GPUs that can present to the window, the
  engine takes the best kind first (discrete, integrated, virtual, other, software last), then Vulkan before
  DX12. A discrete GPU through DX12 beats an integrated one through Vulkan. The `FRESNEL_GPU_BACKEND` environment
  variable (`vulkan` or `dx12`) restricts the choice to one API, to test either. No GL, Metal or web backends are
  compiled.
- **DX12 compiles shaders with FXC**, which ships with Windows, never with a DXC found on the `PATH`. Shipping
  DXC (the `static-dxc` feature or the DLLs beside the game) is decided when a shader needs Shader Model 6.
- **`fresnel_render` knows neither `winit` nor the platform**: `Renderer::new` takes any window that gives raw
  window and display handles. **`fresnel_platform` depends on `fresnel_render`** and owns the renderer: it creates
  it with the window, resizes it with the window, and calls it after the presentation of each visible frame.
  Games describe what to draw through resources (`ClearColor` for now) and never call the renderer.
- **VSync on is `Fifo`**; off is `Immediate`, else `Mailbox`, else `Fifo`. The surface keeps at most 2 frames in
  flight, and prefers an sRGB format.
- **Frame pacing is a resource, `FramePacing`** (VSync on or off, optional frame rate limit), set at startup by
  `WindowSettings` and changed by the presentation while the game runs. The runner applies a change after the
  frame.
- **The frame limiter lives in the runner and waits before the frame starts**, not between the simulation and
  the display: the frame then shows the freshest game state, without the wait added to input latency. It sleeps
  until 1 ms before the deadline, then spins while yielding the core, for the precision the OS's sleep lacks.
- **Surface trouble is handled, not reported**: an outdated or suboptimal surface is configured again, a lost one
  created again, a frame with no image skipped. A lost GPU device ends the run with an error.

Details: [rendering.md](../architecture/rendering.md#gpu-device-and-surface),
[platform.md](../architecture/platform.md).

## Consequences
- The development machine renders through the same API as Linux and the Steam Deck: driver differences show up
  on Windows first, not on players' machines.
- On Windows machines whose Vulkan driver is missing or broken (some old Intel integrated GPUs), the engine falls
  back to DX12 without the player doing anything.
- FXC is slow and limited to Shader Model 5.1: fine for sprites and deferred lighting; compute-heavy features
  (radiance cascades, GPU particles) may need DXC on DX12, an open question until then.
- Games get a window that draws, with VSync and a frame limit, without touching the GPU.
- The renderer is not yet reachable from presentation systems (to upload textures, for instance): the sprite
  renderer ([issue #35](https://github.com/PolyFacto/Fresnel/issues/35)) decides how presentation hands it data.
- With a limit and VSync off, the limiter spins up to 1 ms per frame (at most 1/7 of a core at 144 FPS).
- The window demo checks all of it by hand: CI runners have no GPU.

## Rejected alternatives
- **DX12 first on Windows**: the most common choice of Windows games, but in wgpu it means a different backend on
  the development machine and on the Deck, and DXC's DLLs to ship and keep matched.
- **wgpu's power preference (`request_adapter`) instead of ranking the adapters**: it does not say which API
  wins on a machine offering both, and logs nothing of the other candidates.
- **The renderer as a world resource, drawn by a presentation system**: drawing must come after every other
  presentation system, which the schedule only guarantees by stage order the game controls; and the frame would
  be presented from a worker thread. Possible later if presentation systems need the GPU directly.
- **The limiter inside the renderer, before acquiring the image**: simpler wiring, but the wait would sit between
  the simulation and the display, showing a game state up to one frame old.
- **Sleeping alone in the limiter**: the OS may wake the thread up to a millisecond late, so the frame rate would
  fall below the limit.
