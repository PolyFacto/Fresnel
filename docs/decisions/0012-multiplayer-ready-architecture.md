# 0012 — Multiplayer-ready architecture

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
No game needs networking yet, but the studio wants online multiplayer to remain possible without rewriting the engine.
Retrofitting networking into an engine not designed for it usually means rewriting the simulation layer.

## Decision
- **Server-authoritative model**: the server owns the game state; clients send inputs and receive state.
  Two hosting modes, same code: **listen server** (one player hosts) and **dedicated server**.
- **No strict determinism required** (no lockstep): the server is the single source of truth.
- **No networking code now.** The architecture is prepared instead:
  - **Headless simulation**: the game simulation runs without window, GPU, audio or input. A dedicated server
    (Linux first) must build without linking rendering, audio or editor crates.
  - **Strict separation** between game state (simulation) and presentation (rendering, audio, UI, effects).
  - **Fixed-timestep simulation** (already required by [ADR 0011](0011-hardware-targets.md)).
  - **Inputs as commands**: player input becomes timestamped commands consumed by the simulation, never read directly by gameplay code.
  - **Stable entity identity** usable across machines (network IDs separate from local ECS IDs).
  - **Serializable state**: components that matter to gameplay can be serialized (shared with save games and replication).
  - Gameplay scripts (Luau) know whether they run on the server (authoritative logic) or the client (cosmetics, UI).
- **Later, when a game needs it**: state replication with delta compression and interest management, client-side
  prediction and reconciliation for the local player, interpolation for remote entities.
- **Transport**: Steam Networking Sockets (relay, NAT traversal) and Steam lobbies / matchmaking through `steamworks`,
  behind a transport abstraction so a dedicated server or a non-Steam transport remain possible.

## Consequences
- Moderate cost today: discipline in the simulation/presentation split and in input handling.
- Online co-op becomes an engine feature to add, not a rewrite.
- Server authority provides a natural defense against cheating.
- Online play with thousands of entities (horde games) will be bandwidth-bound: interest management and compact
  deltas will be mandatory for such games.

## Rejected alternatives
- **Deterministic lockstep**: very constraining (floating-point determinism across machines, physics, scripts), fragile, poor for drop-in co-op.
- **Peer-to-peer without authority**: cheating and desync issues.
