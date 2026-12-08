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
| `spatial.bucket` | Buckets every enemy into a uniform grid (counting sort, contiguous arrays, no allocation) | Spatial partitioning, in sequence |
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
- **The sequential grid rebuild is the next bottleneck**: 43 % of the tick on 16 workers at 10,000 enemies, 55 %
  at 100,000, while the workers are busy less than half the time. The engine's spatial partition (collisions v1)
  will build it in parallel: [issue #27](https://github.com/PolyFacto/Fresnel/issues/27).
- **Structural changes are cheap at this rate**: about 115 deaths and respawns per second cost 1 to 3 µs of
  commands per tick. `combat.deaths` costs its scan of every enemy's health (2.5 ns per enemy), in sequence.
- The schedule itself is invisible: the tick is its systems, plus a few microseconds.
