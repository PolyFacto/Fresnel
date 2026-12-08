# 0025 — Shaders in WGSL, embedded in the binary and validated in CI

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
The orthographic camera ([issue #34](https://github.com/PolyFacto/Fresnel/issues/34)) brings the engine's first
shader: debug lines, drawn through the camera. Every later rendering feature (sprites, G-buffer, lighting,
radiance cascades, post-processing) will add more. The shader language must work on both compiled backends,
Vulkan and DX12 ([ADR 0024](0024-gpu-device-surface-and-frame-pacing.md)), and shader errors must surface before
the founder runs a demo: CI runners have no GPU.

wgpu takes WGSL, SPIR-V (Vulkan only, unless translated) and GLSL. Its shader translator, naga, turns WGSL into
SPIR-V for Vulkan and HLSL for DX12 (compiled by FXC there).

## Decision
- **Shaders are written in WGSL**, the language wgpu is built around (wgpu's `wgsl` feature).
- **They live beside the Rust code that uses them** (`crates/fresnel_render/src/shaders/*.wgsl`) and are
  **embedded in the binary** (`include_str!`): no shader file to ship or to find at runtime.
- **Each shader has a unit test that parses and validates it with naga** (re-exported by wgpu): a shader that
  does not compile fails CI without a GPU.
- Shader hot reload, modules shared between shaders (imports) and an offline compilation step are decided when a
  shader needs them.

## Consequences
- Nothing to install, nothing to build before compiling the engine; the same source runs on Vulkan and DX12.
- naga validates WGSL strictly: most shader errors show at test time, with a line number.
- WGSL has no `#include`: the first shaders that share code (the camera's uniform block, PBR functions) will
  need a small in-house concatenation step or naga's module support.
- Features naga cannot translate for DX12 through FXC (Shader Model 6 operations such as wave intrinsics) stay
  out of reach until the DXC question of [open-questions.md](../open-questions.md) is settled.

## Rejected alternatives
- **Slang** (or HLSL) compiled offline to SPIR-V: richer language (modules, generics) and better tools for large
  shader code bases, but a compiler to install and run at build time, and SPIR-V reaches DX12 only through
  naga's SPIR-V front end, less mature than its WGSL one. Worth revisiting if the lighting shaders outgrow WGSL.
- **GLSL**: second-class in wgpu (translated through naga's GLSL front end), no gain over WGSL.
- **Shaders loaded from files at runtime**: needed later for hot reload, but files to ship and locate for no
  benefit today.
