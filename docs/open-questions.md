# Open questions

Topics to discuss. Once settled, a topic moves to `decisions/` or to the relevant document, then is removed from here.

## Dependencies (pending approval)

- [ ] **Text shaping and fonts** (CJK, see ADR 0014): e.g. `rustybuzz` for shaping, in-house glyph atlas.
- [ ] **Localization format**: string tables in RON, or Fluent (`fluent`) for plural/gender rules.

## Technical

- [ ] **Benchmark regressions in CI** (ADR 0015): shared CI runners are too noisy for wall-clock benchmarks
  ([ADR 0016](decisions/0016-benchmark-tooling.md)). Options: a dedicated machine running `cargo bench` against a
  stored baseline, or instruction counting (deterministic, Linux only, needs Valgrind). To settle once the ECS and job
  system have benchmarks worth guarding.
- [ ] **DXC on DX12** ([ADR 0024](decisions/0024-gpu-device-surface-and-frame-pacing.md)): DX12 compiles shaders
  with FXC (Shader Model 5.1). If a feature needs Shader Model 6 on DX12, choose between wgpu's `static-dxc`
  feature (a larger binary) and shipping `dxcompiler.dll` and `dxil.dll` beside the game.
- [ ] **Adaptive music**: layers and transitions driven by the game (streaming is settled by
  [ADR 0062](decisions/0062-audio-output-mixer-and-voices.md)).
- [ ] **Crash reports from players**: release builds log a panic backtrace only when `RUST_BACKTRACE` is set. Shipping
  readable backtraces needs symbols (kept in the binary, or stored per build and resolved on our side) and a way for
  players to send the log; to settle before the first public build. Native crashes (not panics) are not logged at all.

- [ ] **Sprites without 3D models** ([ADR 0037](decisions/0037-blender-sprite-rendering.md)): hand-painted or pixel
  art sprites have no normals, depth or material layers. Making those layers optional, with defaults (flat facing
  the camera, mid roughness, no metal), would let such sprites into the same pipeline. To settle when a game or
  modders need it.
- [ ] **Installed size of compressed sprites** ([ADR 0041](decisions/0041-gpu-texture-compression.md)): `.ftex`
  pages are stored as the GPU reads them, larger on disk than PNG (7.8 MB against 2.1 MB for the test model, before
  mipmaps added about half, [ADR 0048](decisions/0048-sprite-mipmaps.md)), though Steam's download compresses them below the PNGs (0.5 MB). A content archive compressed at shipping time (0.8 MB
  with deflate) would shrink the installed game; to settle with the first game's packaging, if its size matters.
