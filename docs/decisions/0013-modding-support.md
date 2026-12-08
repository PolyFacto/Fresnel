# 0013 — Modding support

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
Mods greatly extend the lifetime of indie games (new items, enemies, maps). Luau scripting and data-driven content
make it natural, provided the engine is designed for it from the start.

## Decision
The engine is designed so that games **can** support mods; each game decides whether it actually ships mod support.

- **Data-driven content**: game content (items, enemies, abilities, scenes) is defined in data files (RON) and Luau scripts,
  not hard-coded in Rust.
- **Layered virtual file system**: the game's content is the base layer; mods are layers that add or override files,
  in a defined load order.
- **Sandboxed Luau**: scripts have no direct access to the OS, file system or network; only the engine API exposed to them.
  Execution limits protect against runaway scripts.
- **Mods in release builds**: release builds can load mod content from source formats (RON, Luau, images),
  or mods are cooked with tools provided to modders. To be decided when the first game ships mod support.
- **Distribution**: Steam Workshop (UGC API) through `steamworks`.

## Consequences
- Data-driven design also speeds up the founder's own iteration (no rebuild for content changes).
- The scripting API becomes a semi-public contract once mods exist: versioning and stability matter.
- Sandboxing is a security requirement, since mods are third-party code running on players' machines.
- In multiplayer, mods must match between server and clients (to be handled with [ADR 0012](0012-multiplayer-ready-architecture.md)).
