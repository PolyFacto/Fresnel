# 0018 — Systems and scheduling: access from parameter types, conflict order by addition, audited `unsafe` core

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
[ADR 0007](0007-in-house-archetype-ecs.md) asks for systems that declare their access so that they run in parallel
automatically on the job system ([ADR 0017](0017-job-system.md)). Two systems writing different components of
the same table must then write different columns of one table from two threads at once: Rust's borrows cannot
express that, and the storage had no `unsafe` code until now. Results must not depend on which thread runs what
([coding conventions](../process/coding-conventions.md#simulation-rules-multiplayer-and-replays)), and a frame's
scheduling must not allocate.

## Decision
- **A system is a function** (or closure) whose parameters are system parameters: `Query<Q, F>`, `Res<R>`,
  `ResMut<R>`, `Commands`, `&JobSystem`. Its access is **derived from the parameter types**, never declared
  separately: a system cannot reach anything its access does not name. Two parameters of one system that
  conflict are rejected when the system is added.
- **Conflicts are by component and resource type**: two systems conflict if one writes a component or resource
  the other reads or writes, whatever their filters.
- **Deterministic order**: within a stage, conflicting systems run in the order they were added, unless an
  explicit constraint (`Schedule::order`) says otherwise. The plan is a topological order of the constraints
  that keeps the order of addition elsewhere; each system depends on the earlier systems it conflicts with or
  is constrained after. Cycles are rejected when the constraint is added.
- **Stages** are sync points: a stage runs its systems, then applies their deferred commands, system by system
  in plan order. Simulation and presentation are **separate schedules** (the fixed-timestep loop runs the first
  0..n times per frame, the second once), not stages of one.
- **Deferred commands** (spawn, despawn, insert, remove, any closure on the world): applied at the end of the
  stage. A deferred spawn returns no handle: handles are allocated when commands apply, in a deterministic
  order, so they are the same at every run. A closure command covers "spawn, then link".
- **Resources**: at most one value per type in the world, opted in with `impl Resource for T {}` like components.
  A stage whose systems need a missing resource fails with an error, before running.
- **Execution**: a stage's plan is a `fresnel_jobs::DependencyGraph` of its systems, built once (and rebuilt
  only when systems or constraints change); a run visits it with a function that borrows the world for that
  run only. No allocation per run.
- **The `unsafe` core**: columns and resources live in a `SharedCell`, which hands out mutable access through a
  shared reference under a documented contract. Queries reach columns through it (the former safe
  "offer every column" mechanism is gone, as it could not serve two systems at once). Every `unsafe` block
  states why the contract holds; the crate's tests run under **Miri** in CI.

Details: [ecs.md](../architecture/ecs.md#systems-and-schedule).

## Consequences
- Game code writes plain functions; parallelism and ordering follow from what they read and write.
- A system's result never depends on thread timing: conflicting systems always run in the same order, and
  commands apply in plan order.
- `fresnel_ecs` now contains `unsafe` code. It is confined to a few functions with written contracts, and the
  soundness of a run rests on the scheduler ordering every conflicting pair, which tests check (including a
  mutation check) and Miri runs over.
- Conflicts by type are coarse: two systems writing `Position` of disjoint entity sets (`With<Player>` /
  `Without<Player>`) still run one after the other. Refining with filters is possible later if profiles show
  the need.
- A deferred spawn costs about four times a direct spawn (one allocation per command); a frame spawning
  1,000 entities through commands spends about 0.1 ms on it.
- `Query` now names the system parameter; the type that keeps a query's cache is `QueryState`.

## Rejected alternatives
- **Systems declaring their access separately** from what they use: a wrong declaration would be a data race.
- **A lock (or borrow flag) per column**, checked at run time: keeps the storage free of `unsafe` code, but turns
  scheduling bugs into panics or waits during play instead of preventing them, and costs atomic operations per
  column and archetype on every query.
- **Running conflicting systems in completion order** (first ready, first run): faster to start, but results
  would depend on thread timing.
- **Rebuilding a task graph every frame**, or spawning one job per system through a scope: allocations every
  frame.
- **Reserving entity handles atomically for deferred spawns**: handles would depend on which system reserved
  first, hence on thread timing.
