# 0022 — Math library, GPU uploads and async helper

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
M2 (first pixels) starts the rendering code. Before writing it, three dependency questions left open by the
allowlist ([ADR 0003](0003-dependency-policy.md), [issue #31](https://github.com/PolyFacto/Fresnel/issues/31))
need an answer:

- **Math**: vectors, matrices and quaternions for transforms, cameras and projections. `fresnel_core` is the
  crate planned to own them ([overview](../architecture/overview.md)).
- **GPU uploads**: vertex, instance and uniform data reaches wgpu as bytes. Viewing a typed slice as bytes is a
  cast that is sound only for types without padding or invalid bit patterns.
- **Blocking on wgpu futures**: wgpu exposes adapter and device requests as futures. The engine has no async
  runtime and needs none: it waits for them once, at startup.

Constraints: the dependency policy keeps the engine core in-house but avoids reinventing what brings nothing to
the games; `unsafe` is allowed only when necessary; the simulation must not need bit-exact floating-point results
across machines ([ADR 0012](0012-multiplayer-ready-architecture.md) rejected lockstep).

## Decision
- **Math: `glam`**, re-exported by `fresnel_core` as `fresnel_core::math`. Engine crates, games and the Luau
  bindings use the re-export, never `glam` directly, so the version is pinned in one place and the library could
  be replaced without touching game code. `glam`'s `bytemuck` feature is enabled so that its types can be
  uploaded as they are. Other features (`serde` for the scene format) are enabled when a task needs them.
- **GPU uploads: `bytemuck`**. GPU-facing structs derive its `Pod` and `Zeroable` traits, whose derive checks
  the layout at compile time; casts to bytes go through it instead of hand-written `unsafe`.
- **Blocking on futures: an in-house `block_on` in `fresnel_render`**. It parks the calling thread and is woken
  through a waker built on `std::task::Wake` (an `Arc` holding the thread handle), so a future that is not ready
  on the first poll costs no CPU while it waits. About twenty lines, no `unsafe`.

`glam` and `bytemuck` join the allowlist in ADR 0003. They are added to the workspace manifest by the first task
that uses them, not before.

## Consequences
- No in-house vector and matrix code to write, test and optimize: `glam` is SIMD-backed, widely used, and its
  types are what most Rust graphics code and examples expect.
- `bytemuck` adds no compile time: wgpu already depends on it (`wgpu`, `wgpu-core` and `wgpu-types` 31.0.1).
- The engine API exposes `glam` types through the re-export. Replacing `glam` later would mean providing the same
  types under `fresnel_core::math`, not a free change; the re-export keeps it contained to the engine.
- Floating-point results may differ between CPUs or builds (SIMD paths, fused operations). This is acceptable
  under server authority. Tests check computed values against a tolerance; determinism tests compare runs of
  the same build on the same machine, which stay bit-identical.
- One small piece of async plumbing to maintain in `fresnel_render`, with its own tests.

## Rejected alternatives
- **In-house math types in `fresnel_core`**: weeks of work and a steady source of subtle bugs (rotations,
  inverses, handedness) for no gain specific to the games; SIMD performance would have to be matched by hand.
- **In-house byte casts**: an `unsafe` block per GPU-facing type, each relying on a layout invariant that nothing
  checks; exactly the kind of code `bytemuck` exists to remove.
- **`pollster`** for blocking on futures: a dependency for code used twice at startup, that the standard library
  now covers in a few lines.
- **A no-op waker with a polling loop**: even shorter, but it spins a core at full load if a future is not ready
  on the first poll.
