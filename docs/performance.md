# Performance

> Living document. Reference measurements of the engine, following [ADR 0015](decisions/0015-profiling-and-metrics.md):
> a stress scene per side of the engine, measured at the end of each milestone, so that a regression or a gain
> shows against the same workload. Stress scene of the simulation: [issue #13](https://github.com/PolyFacto/Fresnel/issues/13).

## Simulation stress scene

A horde of enemies in an arena, run headless at 60 ticks per second: the work of a horde game's simulation
(ECS, schedule, job system), without rendering. Code: `crates/fresnel_app/examples/stress_scene/horde.rs`.

| System | Does | Exercises |
|---|---|---|
| `hero.move` | The hero circles the arena | A resource written every tick |
| `spatial.bucket` | Gathers the positions (`par_map_into`) and rebuilds the engine's spatial grid ([physics.md](architecture/physics.md)) | Spatial partitioning, in parallel |
| `combat.contact` | Enemies in the hero's aura lose health | A light parallel loop |
| `combat.deaths` | Dead enemies are despawned and respawn at a random point (seeded stream) | Structural changes through `Commands` |
| `ai.steer` | Each enemy chases the hero when close, wanders otherwise, and keeps away from the neighbours found in the 3×3 cells around it | Interactions between entities, a heavy parallel loop |
| `physics.move` | Integrates velocities, stays in the arena | A light parallel loop |

- **Steady cost.** The arena grows with the horde (one enemy per square meter), enemies roam where they spawned and
  the dead come back elsewhere: the density, hence the work per enemy, stays the same at any size and from one
  tick to the next. After a warm-up of 300 ticks (enemies spawned at random spread apart), consecutive blocks of
  300 ticks differ by less than 5 %, at 10,000 as at 100,000 enemies.
- **Deterministic.** The same seed gives the same horde on any number of workers (`tests/stress_determinism.rs`):
  every run measures the same ticks.

## How to measure

Release build, on a machine doing nothing else, plugged in.

| Command | Gives |
|---|---|
| `cargo bench -p fresnel_app --bench stress_tick` | Time of one tick at 10,000 and 100,000 enemies, on 1 worker and on every worker, with confidence intervals; for before/after comparisons with criterion baselines ([coding conventions](process/coding-conventions.md#benchmarks)) |
| `cargo run -p fresnel_app --example stress_scene --release --features profiling [-- <enemies>]` | After the warm-up, 600 ticks on 1 worker then on every worker: tick time (mean, median, 99th percentile, max), time of each system, share of the workers' time spent working |

The per-system times are the profiling zones of the systems: wall time on the worker that ran the system,
including its own parallel loop. Systems run at the same time, so their shares of the tick add up to more than
100 % on several workers. The demo runs with profiling, the benchmark without: they agree within a few percent.

**Noise**: two runs of the same code on the M1 machine differ by up to 4 % (criterion even calls some of these
differences significant). A change smaller than that is not a result; repeat the comparison before claiming it.

A new baseline is recorded below at the end of each milestone, and whenever a change moves these figures on
purpose.

## Baselines

### M1 — Core runtime (December 2026)

Intel Core i9-9900K (8 cores, 16 threads, 3.6 GHz), 64 GB of RAM, Windows 11, rustc 1.100.1, release profile.

Tick time, `cargo bench -p fresnel_app --bench stress_tick`:

| Enemies | 1 worker | 16 workers | Speed-up | Share of the 60 Hz budget (16 workers) |
|---|---|---|---|---|
| 10,000 | 1.38 ms | 0.38 ms | ×3.7 | 2 % |
| 100,000 | 15.9 ms | 3.05 ms | ×5.2 | 18 % |

Time per system, `stress_scene` demo, mean over 600 ticks (µs):

| Zone | 10,000, 1 worker | 10,000, 16 workers | 100,000, 1 worker | 100,000, 16 workers |
|---|---|---|---|---|
| Tick (`app.tick`) | 1,287 | 350 | 14,986 | 3,142 |
| `hero.move` | 0 | 0 | 1 | 1 |
| `spatial.bucket` | 124 | 150 | 1,772 | 1,730 |
| `combat.contact` | 11 | 12 | 119 | 38 |
| `combat.deaths` | 24 | 40 | 247 | 285 |
| `ai.steer` | 1,059 | 162 | 12,618 | 1,338 |
| `physics.move` | 16 | 16 | 170 | 49 |
| `ecs.commands` | 1 | 2 | 2 | 3 |
| 99th percentile tick | 1,671 | 504 | 17,231 | 4,391 |
| Workers busy | 96 % | 35 % | 100 % | 44 % |

What it means for the games:

- **10,000 enemies cost 2 % of a frame** on this machine, 100,000 cost a fifth: the simulation side leaves the
  frame to rendering, scripts and physics. The targets of [ADR 0011](decisions/0011-hardware-targets.md) (Steam
  Deck: 4 cores, 8 threads) have fewer and slower cores: to measure on that hardware before trusting these
  margins there.
- **Steering among neighbours is the main cost** (110 to 125 ns per enemy on one core: 9 grid cells, a few
  neighbours, square roots) and splits well: ×6.5 at 10,000 enemies, ×9.4 at 100,000.
- **The sequential grid rebuild was the next bottleneck**: 43 % of the tick on 16 workers at 10,000 enemies, 55 %
  at 100,000, while the workers were busy less than half the time. It is now parallel: see the next baseline.
- **Structural changes are cheap at this rate**: about 115 deaths and respawns per second cost 1 to 3 µs of
  commands per tick. `combat.deaths` costs its scan of every enemy's health (2.5 ns per enemy), in sequence.
- The schedule itself is invisible: the tick is its systems, plus a few microseconds.

### Parallel spatial grid ([#27](https://github.com/PolyFacto/Fresnel/issues/27), December 2026)

Same machine and commands as M1. The grid is the engine's (`fresnel_physics`, [ADR 0021](decisions/0021-physics-crate-and-parallel-spatial-grid.md)):
positions gathered in parallel, then a two-pass parallel counting sort.

Tick time, `cargo bench -p fresnel_app --bench stress_tick`, and change from M1 (criterion, against a baseline
recorded on the same machine just before the change):

| Enemies | 1 worker | 16 workers | Speed-up | Share of the 60 Hz budget (16 workers) |
|---|---|---|---|---|
| 10,000 | 1.39 ms (+1.9 %, noise) | 0.297 ms (−16 %) | ×4.7 | 2 % |
| 100,000 | 14.6 ms (−2.9 %, noise) | 1.78 ms (−40 %) | ×8.2 | 11 % |

Time per system, `stress_scene` demo, mean over 600 ticks (µs):

| Zone | 10,000, 1 worker | 10,000, 16 workers | 100,000, 1 worker | 100,000, 16 workers |
|---|---|---|---|---|
| Tick (`app.tick`) | 1,320 | 280 | 14,652 | 1,696 |
| `hero.move` | 0 | 0 | 1 | 0 |
| `spatial.bucket` | 111 | 88 | 1,098 | 301 |
| `combat.contact` | 12 | 18 | 128 | 73 |
| `combat.deaths` | 24 | 43 | 248 | 425 |
| `ai.steer` | 1,097 | 156 | 12,948 | 1,332 |
| `physics.move` | 16 | 17 | 168 | 45 |
| `ecs.commands` | 1 | 2 | 2 | 2 |
| 99th percentile tick | 1,537 | 414 | 18,233 | 2,085 |
| Workers busy | 96 % | 50 % | 100 % | 87 % |

What it means for the games:

- **The grid no longer holds the tick back**: 18 % of the tick at 100,000 enemies on 16 workers (55 % at M1),
  5.7 times faster. The workers are busy 87 % of the tick instead of 44 %.
- **Steering among neighbours is again the main cost**, and the tick follows it: at 100,000 enemies it is 79 %
  of the tick on 16 workers.
- **At 10,000 enemies the grid is still a third of a short tick** (88 µs of 280): the work is small, and waking
  the workers for each pass costs about as much as the work. Not worth more effort at 2 % of a frame.
- `combat.deaths` (a sequential scan) takes longer on 16 workers than on one: it runs while steering keeps every
  core busy, sharing a core with it. It is not on the tick's critical path.

## Sprite preparation

The CPU side of the sprite renderer ([rendering.md](architecture/rendering.md#sprites)): the presentation system
`render.sprites` gathers the sprites at their interpolated position, sorts them from the farthest to the
nearest, puts them in that order and cuts the batches. The GPU is not involved.

| Command | Gives |
|---|---|
| `cargo bench -p fresnel_render --bench sprite_prepare` | Time of one preparation at 10,000 and 100,000 sprites scattered over the ground in 2:1 dimetric, two textures, on 1 worker and on every worker |
| `cargo run -p fresnel_platform --example sprites --features profiling --release [-- <creatures>]` | The whole frame in a window: frames per second, sprites and draw calls |

### First measure ([#35](https://github.com/PolyFacto/Fresnel/issues/35), December 2026)

Same machine as M1 (Intel Core i9-9900K, 8 cores, 16 threads), Windows 11, rustc 1.100.1, release profile.

| Sprites | 1 worker | 16 workers | Share of the 60 Hz budget (16 workers) |
|---|---|---|---|
| 10,000 | 0.435 ms | 0.332 ms | 2 % |
| 100,000 | 6.30 ms | 3.00 ms | 18 % |

Breakdown at 100,000 sprites, measured once by timing each step (16 workers / 1 worker): gather 0.6 / 0.9 ms,
sort 1.7 / 4.0 ms, fill 0.8 / 1.3 ms, batches 0.2 / 0.2 ms.

What it means for the games:

- **10,000 sprites cost 2 % of a frame** on this machine: the target scale of a horde game is affordable.
- **The sort is the main cost.** Its key is a single 128-bit integer (depth, texture, entity, row); batches are
  sorted in parallel, but the last merges run on fewer and fewer cores. Starting from the previous frame's
  order (it barely changes from one frame to the next), or a radix sort, would be the next steps if a game needs
  more. With the G-buffer (M4), opaque sprites need no depth sort.
- **The speed-up is small at 10,000 sprites** (×1.3): each step is short, and waking the workers costs about as
  much as the work.
- The sprite demo draws 5,000 sprites in 16 draw calls at the display's refresh rate (360 Hz with VSync on an
  RTX 4070 Ti, 1280×720).

