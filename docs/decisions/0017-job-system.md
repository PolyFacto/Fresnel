# 0017 — Job system: lock-free work stealing, scoped jobs, explicit pool

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
The engine must use every core to reach its targets ([ADR 0011](0011-hardware-targets.md)): thousands of
entities at 60 FPS, on 8-thread machines such as the Steam Deck. The job system is built in-house
([ADR 0003](0003-dependency-policy.md)) and is the base of the ECS scheduler, physics, render preparation and asset
loading. The founder asked for a **lock-free** design.

## Decision
- **Work stealing**, one worker thread per logical CPU, each with a **Chase-Lev deque**; external threads submit
  through a lock-free slot array. **No lock anywhere**: queues, completion signals and sleep/wake are atomic
  operations; idle threads park through the OS primitive behind `std::thread::park`.
- **Scoped, blocking operations**: `join`, `parallel_for`, `scope` and task graph runs return once their work is
  done, so jobs borrow the caller's data. `join` and `parallel_for` allocate nothing (jobs live on the waiter's
  stack); task graphs are built once and run every frame without allocation.
- **Help while waiting**: a worker waiting for jobs runs other jobs, so jobs may wait for jobs without deadlock.
- **An explicit `JobSystem` value**, created by the engine and passed to systems, not a global: tests get isolated
  pools, and several pools can coexist (editor and game). A job may use another pool, blocking like an external
  thread.
- **All cores run workers**; a thread outside the pool that calls into it blocks until its work is done, instead
  of running jobs itself.
- **Panics** in jobs are caught and resumed on the waiting thread once every job of the operation has finished.
- **Verification**: lock-free primitives are model-checked with `loom` (added to the allowlist, tests only), and
  the crate's tests run under Miri in CI.

Details: [jobs.md](../architecture/jobs.md).

## Consequences
- Parallel code is written as ordinary borrowing code; no reference counting or copies of the data jobs work on.
- A paused or preempted thread never blocks the others: no lock convoys, no priority inversion.
- The crate holds most of the engine's `unsafe` code so far (type-erased jobs, deque buffers, raw pointers to
  latches). It is confined to `fresnel_jobs`, documented block by block, and checked by loom and Miri, but loom
  does not explore every effect of the sequentially consistent fences: those orderings follow a published,
  proven algorithm and must not be changed without that proof.
- Job order is nondeterministic: simulation code must not depend on it (rule added to the coding conventions).
- The main thread does not run jobs while it waits for the pool: one wake-up (under a microsecond) per call from
  the main thread. The engine makes few such calls per frame (one task graph run, typically).

## Rejected alternatives
- **`rayon`**: the reference design, but outside the dependency policy, a global pool by default, and no reusable
  task graph.
- **Mutex-protected queues**: simpler and easier to prove, but a worker preempted while holding the lock stalls
  every other one, and the founder asked for lock-free.
- **Main thread as a worker with its own deque**: one fewer wake-up per call, but only one thread could own that
  slot, and work stolen from it would tie the frame's progress to jobs the main thread picked up. To reconsider
  if profiles show the hand-over cost.
- **Fibers (stackful job switching, as in some AAA engines)**: lets jobs wait without nesting, but needs
  platform-specific context switching (`unsafe` assembly or a new dependency) for no gain the games need yet.
