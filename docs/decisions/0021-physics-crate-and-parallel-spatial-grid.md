# 0021 — Physics crate and parallel spatial grid

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
The M1 stress scene ([performance.md](../performance.md)) rebuilds a uniform spatial grid every tick with a
sequential counting sort. On 16 workers it was 43 % of the tick at 10,000 enemies and 57 % at 100,000, while
the workers were busy less than half the time: every other system split its work, this one did not
([issue #27](https://github.com/PolyFacto/Fresnel/issues/27)).

The grid lived in the stress scene, an example. The engine's own spatial partition was planned for collisions
v1 (M5), and would face the same cost. Parallelizing the example's grid alone would have meant writing the same
code again in M5.

## Decision
- **`fresnel_physics` is created now**, ahead of M5, with the broadphase only: `SpatialGrid`, a uniform grid of
  square cells over the ground plane, holding points. Collisions v1 builds on it. The crate depends on
  `fresnel_core` and `fresnel_jobs` only: the grid takes a slice of points, not a query.
- **Full rebuild every tick**, in a compact layout: every point in one array grouped by cell, and the start of
  each cell in another. Finding the points near a place reads a few contiguous runs.
- **Parallel rebuild in two passes**, each a stable counting sort:
  1. the points are cut into fixed chunks; each chunk sorts its points by *band* (a range of whole rows of cells);
  2. each band gathers its points from every chunk, in chunk order, and sorts them by cell into its own range.

  Each job writes only its chunk or its band: no locks, no atomics, no `unsafe`. The points of a cell keep their
  input order, so the grid never depends on the threads ([ADR 0012](0012-multiplayer-ready-architecture.md)).
- **Gathering from the ECS in parallel**: `Query::par_map_into` (and `QueryState::par_map_into`) map every item
  of a query into a `Vec`, in query order, each batch writing its own slots. The scene gathers positions with
  it, then rebuilds the grid from the slice.

## Consequences
- Stress scene on 16 workers: the tick is 40 % shorter at 100,000 enemies (2.95 → 1.78 ms) and 16 % at 10,000
  (356 → 297 µs). On one worker it costs the same as before.
- The grid holds about 12 bytes per point of staging buffers besides its result, kept between rebuilds so that
  nothing is allocated per tick.
- A grid holds points, not entities or shapes yet: collisions v1 adds what it needs (a handle per point, radii),
  with the game that needs it.
- `par_map_into` is a general tool: any system that needs a component as a contiguous slice (render
  preparation, GPU buffers) gathers it in parallel the same way.

## Rejected alternatives
- **Parallelizing the stress scene's grid only**: throwaway code, written again in M5.
- **Per-chunk counts over every cell** (the textbook parallel counting sort): one counter per chunk and per cell,
  about 20 MB at 100,000 points, and a prefix sum over all of them every tick.
- **Atomic counters shared by all threads**: the order within a cell would depend on the threads, and
  contention on busy cells would serialize the work.
- **Updating the grid instead of rebuilding it**: almost every entity moves every tick in the games targeted; an
  incremental structure costs more per move and is harder to keep deterministic.
- **Gathering positions inside the grid, from an iterator**: a sequential copy, measured at 10 % of the tick at
  100,000 enemies on 16 workers.
