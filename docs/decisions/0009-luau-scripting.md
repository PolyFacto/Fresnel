# 0009 — Luau scripting with hot reload

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
The engine core must be fast, but gameplay needs fast iteration, ideally without recompiling Rust,
and ideally in a language the founder can read and tweak.

## Decision
- **Rust** for the engine core and everything performance-critical.
- **Luau** for gameplay scripting.
- **Hot reload** of Luau scripts and assets while the game and editor run.

## Consequences
- Gameplay iterates in seconds, without a Rust rebuild.
- Luau is typed (gradual typing), sandboxable, fast, and has native code generation for x64.
- A binding layer (engine API exposed to Luau) must be designed and maintained.
- Clear boundary needed: heavy per-entity loops stay in Rust and are exposed as batched calls (see [scripting.md](../architecture/scripting.md)).
- Embedding requires the Luau VM (C++), integrated through `mlua` with its Luau feature.

## Rejected alternatives
- **Rust only**: every gameplay tweak requires a rebuild; out of reach for the founder.
- **Standard Lua / LuaJIT**: no gradual typing; LuaJIT is less actively maintained.
