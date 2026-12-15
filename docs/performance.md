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

Before the game's stages, the app records where each enemy stood when the tick began (`app.track_positions`):
enemies stand at the engine's `Position`, which a window draws between two ticks ([app.md](architecture/app.md#positions-and-interpolation)).
A stage before the horde's applies the orders to replace it (`horde.spawn`): the first tick spawns the horde,
and the windowed demo changes its size that way.

- **Steady cost.** The arena grows with the horde (one enemy per square meter), enemies roam where they spawned and
  the dead come back elsewhere: the density, hence the work per enemy, stays the same at any size and from one
  tick to the next. After a warm-up of 300 ticks (enemies spawned at random spread apart), consecutive blocks of
  300 ticks differ by less than 5 %, at 10,000 as at 100,000 enemies.
- **Deterministic.** The same seed gives the same horde on any number of workers (`tests/stress_determinism.rs`):
  every run measures the same ticks.
- **Drawn too.** The [sprite stress demo](#sprite-stress-demo) runs the same horde in a window.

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

### Engine positions ([#40](https://github.com/PolyFacto/Fresnel/issues/40), December 2026)

Same machine and commands as M1. The enemies now stand at the engine's `Position` (where they stand and where
they stood when the tick began) instead of a position of the scene's own, so that a window can draw them moving
smoothly: the app copies every position before each tick. Every game with moving entities pays that copy.

Tick time, `cargo bench -p fresnel_app --bench stress_tick`, and change from the previous baseline (criterion,
against a baseline recorded on the same machine just before the change):

| Enemies | 1 worker | 16 workers | Share of the 60 Hz budget (16 workers) |
|---|---|---|---|
| 10,000 | 1.40 ms (−0.8 %, noise) | 0.322 ms (+7.2 %) | 2 % |
| 100,000 | 14.8 ms (−1.2 %, noise) | 1.78 ms (+3.8 %) | 11 % |

The copy itself, `app.track_positions` in the `stress_scene` demo, mean over 600 ticks: 50 µs on 1 worker and
28 µs on 16 at 10,000 enemies; 292 µs and 73 µs at 100,000 (3 ns per enemy on one core).

What it means for the games:

- **Smooth motion costs 2 to 4 % of a tick**, 7 % at 10,000 enemies on 16 workers, where waking the workers
  for one more short pass costs about as much as the copy. 0.2 % of a 60 Hz frame there.
- On one worker the change is within the noise, although the copy costs about 3 % of the tick there: two runs
  differ by up to 4 % (see [How to measure](#how-to-measure)).

## Sprite preparation

The CPU side of the sprite renderer ([rendering.md](architecture/rendering.md#sprites)): the presentation system
`render.sprites` gathers the sprites at their interpolated position, sorts them by material (from the farthest to
the nearest until the G-buffer, [#76](https://github.com/PolyFacto/Fresnel/issues/76)), puts them in that order and
cuts the batches. The GPU is not involved.

| Command | Gives |
|---|---|
| `cargo bench -p fresnel_render --bench sprite_prepare` | Time of one preparation at 10,000 and 100,000 sprites scattered over the ground in 2:1 dimetric, two textures, on 1 worker and on every worker; the same as animated sprites (group `animated sprite prepare`) |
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

### Animated sprites ([#60](https://github.com/PolyFacto/Fresnel/issues/60), December 2026)

Same command (group `animated sprite prepare`): animated sprites of a packed sprite of 8 directions and 2
animations of 16 frames, each frame also advancing their animation (`render.animate`) and picking the image of
each. Same machine as M1, Windows 11, rustc 1.100.1, release profile, 2026-12-09.

| Sprites | 1 worker | 16 workers | Still sprites, 16 workers |
|---|---|---|---|
| 10,000 | 0.78 ms | 0.46 ms | 0.33 ms |
| 100,000 | 9.9 ms | 5.1 ms | 3.3 ms |

- **10,000 animated sprites cost 3 % of a 60 Hz frame**: animating a horde is affordable.
- The extra cost over still sprites (+0.13 ms at 10,000) is advancing the time and finding each sprite's frame
  (an animation looked up by name, then two indices); the sort stays the main cost.
- Still sprites did not slow down: against `main` (`--baseline main`), every case of `sprite prepare` changed by
  −2.5 % to +2.3 %, within the noise.

## Sprite stress demo

The engine's whole frame in a window: the [simulation stress scene](#simulation-stress-scene) at 60 ticks per
second, every enemy drawn as a sprite of one atlas (a pillar at each corner of the arena makes a second texture),
VSync off. Code: `crates/fresnel_platform/examples/sprite_stress/`.

| Command | Gives |
|---|---|
| `cargo run -p fresnel_platform --example sprite_stress --features profiling --release -- --measure` | For 10,000, 50,000 then 100,000 enemies: the 300 warm-up ticks of the stress scene, then 600 ticks of frames measured. Frames per second, frame time (mean, 99th percentile), time of a simulation tick (`app.tick`), preparation of the sprites per frame (`render.prepare`), GPU time per frame (`render.gpu_frame_ns`), draw calls; then a table of them |

Measured with the camera over the whole arena (enemies a few pixels wide), at the default window size, the
overlay hidden: shown, it adds its own CPU and GPU time to the frame. Frames
run one tick at most (a tick every 1/60 s): at hundreds of frames per second, most frames run none, and the 99th
percentile is a frame that ran one. Keys 1 to 5 replace the horde (1,000 to 200,000 enemies), C moves the camera
close behind the hero, F3 shows the overlay: see [rendering.md](architecture/rendering.md#verification).

### M2 — First pixels (December 2026)

Intel Core i9-9900K (8 cores, 16 threads, 3.6 GHz), 64 GB of RAM, NVIDIA GeForce RTX 4070 Ti through Vulkan
(driver 616.92), Windows 11, rustc 1.100.1, release profile with `profiling`, window of 1280×720 pixels, VSync
off. One run of `--measure`:

| Enemies | FPS | Frame, mean | Frame, 99th percentile | Tick | Preparation | GPU | Draw calls |
|---|---|---|---|---|---|---|---|
| 10,000 | 1,134 | 0.88 ms | 1.31 ms | 0.34 ms | 0.36 ms | 0.015 ms | 6 |
| 50,000 | 342 | 2.92 ms | 4.40 ms | 1.12 ms | 1.76 ms | 0.034 ms | 7 |
| 100,000 | 151 | 6.64 ms | 10.4 ms | 2.36 ms | 4.25 ms | 0.058 ms | 7 |

Three runs gave 1,134 to 1,171 FPS at 10,000 enemies, 342 to 382 at 50,000 and 151 to 172 at 100,000: the
windowed figures vary by about 10 % from one run to the next, more than the benchmarks.

Minimum-spec hardware of [ADR 0011](decisions/0011-hardware-targets.md) (GTX 1050 Ti class, Steam Deck): **not
measured yet**, none at hand.

What it means for the games:

- **The M2 goal is met with a wide margin**: 10,000 moving sprites cost under 1 ms per frame, 100,000 still run
  at 150 FPS or more on this machine.
- **The CPU makes the frame, the GPU is idle**: 0.06 ms of GPU at 100,000 sprites, which cover few pixels in
  this view. Scenes filling the screen with large or overlapping sprites, and the lighting of M4, will cost GPU
  time: measured with each rendering milestone.
- **The preparation of the sprites is the largest cost**, every frame: 4.3 ms at 100,000, about twice the tick
  but paid at every frame where the tick is paid 60 times per second. It runs slower here than in its benchmark
  (3.0 ms): the frame's other work shares the cores and their caches. Its sort is the lead to follow
  ([Sprite preparation](#sprite-preparation)) if a game needs more.
- **The tick is 10 to 30 % slower than headless** (2.0 to 2.4 ms against 1.8 ms at 100,000), for the same reason.
- **At 60 FPS, a frame runs one tick and one preparation**: 6.6 ms of 16.7 at 100,000 enemies on this machine,
  under 1 ms at 10,000. The Steam Deck has half the cores, slower ones: the scale of a horde game (about 10,000)
  should hold there with room to spare; 100,000 likely not. To confirm on the hardware.

### G-buffer ([#76](https://github.com/PolyFacto/Fresnel/issues/76), December 2026)

Same machine as M2 (Intel Core i9-9900K, NVIDIA GeForce RTX 4070 Ti through Vulkan, driver 616.92, Windows 11,
rustc 1.100.1, release profile with `profiling`). Sprites now fill the G-buffer, opaque and depth-tested, and are
batched by material instead of by runs along the depth order; a second pass makes the image from the G-buffer
([ADR 0042](decisions/0042-gbuffer-pass.md)). Each figure was taken on this branch and on `main` just before, one
after the other.

Sprite stress demo, one run of `--measure` each, window of 1280×720 pixels, VSync off:

| Enemies | FPS | Frame, mean | Frame, 99th percentile | Tick | Preparation | GPU | Draw calls |
|---|---|---|---|---|---|---|---|
| 10,000 | 1,159 (`main`: 1,168) | 0.86 ms (0.86) | 1.41 ms (1.33) | 0.34 ms (0.33) | 0.31 ms (0.35) | 0.055 ms (0.015) | 4 (6.1) |
| 50,000 | 408 (373) | 2.45 ms (2.68) | 3.95 ms (4.10) | 1.10 ms (1.03) | 1.31 ms (1.59) | 0.108 ms (0.032) | 4 (6.8) |
| 100,000 | 192 (169) | 5.21 ms (5.92) | 7.95 ms (8.41) | 2.11 ms (2.06) | 3.04 ms (3.84) | 0.150 ms (0.055) | 4 (6.5) |

The other demos, overlay shown (F3) or log, VSync on:

| Demo | Window | Draw calls | GPU (`main`) | GPU, this change |
|---|---|---|---|---|
| `sprites` (5,020 sprites, log) | 1280×800 | 19 → 5 | 0.024 ms | 0.067 ms (`render.gbuffer` 0.056, `render.output` 0.009) |
| `test_scene` (48 packed sprites, overlay) | 1280×720 | 17 → 8 | 0.008 ms | 0.029 ms (0.022 + 0.007) |
| `test_scene` | 3440×1440, fullscreen | 17 → 8 | 0.027 ms | 0.108 ms (0.081 + 0.027) |

Sprite preparation, `cargo bench -p fresnel_render --bench sprite_prepare -- --baseline main`: no change beyond
the noise (from −1.8 % to +1.9 %, +5.4 % on every worker at 10,000 still sprites, whose 0.35 ms vary by about as
much between runs).

What it means for the games:

- **Draw calls no longer depend on depth**: one per texture or page, whatever the number of sprites and how they
  mix along the view. The stress demo's 100,000 enemies take 4 draw calls (enemies, pillars, the image, the
  lines).
- **The G-buffer costs the GPU a fixed price per pixel**: about 0.1 ms on this GPU at 3440×1440 (5 million
  pixels), three to four times the blended pass of before, whose cost was almost nil. The GPUs of
  [ADR 0011](decisions/0011-hardware-targets.md) have about a fifth of this one's bandwidth: under 0.5 ms
  expected at 1080p, to confirm on the hardware. Lighting (#77) adds its own pass on top.
- **The CPU's frame did not grow**: the preparation sorts by material instead of depth in the same time, and the
  windowed figures (FPS, preparation) moved within the 10 % that separates two runs of the stress demo.

## Lighting

### Deferred lighting ([#77](https://github.com/PolyFacto/Fresnel/issues/77), December 2026)

Same machine as M2 (Intel Core i9-9900K, NVIDIA GeForce RTX 4070 Ti through Vulkan, driver 616.92, Windows 11,
rustc 1.100.1, release profile with `profiling`). The lighting pass reads the G-buffer and evaluates every point
light at every pixel ([ADR 0043](decisions/0043-deferred-lighting-and-light-units.md)). Measured with a throwaway
scene: the test scene's 36 ground tiles filling the view, the default sun and ambient light, `N` white point lights
spread over the floor 1 m above it, VSync off; GPU zones averaged over 3 s.

| Point lights | Range | `render.lighting`, 1280×720 | `render.lighting`, 3440×1440 |
|---|---|---|---|
| 0 | | 0.011 ms | 0.046 ms |
| 16 | 6 m: each reaches most pixels | 0.043 ms | 0.156 ms |
| 64 | 6 m | 0.136 ms | 0.506 ms |
| 256 | 6 m | 0.507 ms | 1.818 ms |
| 256 | 1 m: each reaches few pixels | 0.322 ms | 1.228 ms |

`render.gbuffer` and `render.output` did not change: 0.020 and 0.007 ms at 1280×720, 0.072 and 0.027 ms at
3440×1440. The test scene demo (3 point lights) spends about 0.02 ms lighting at 1280×720.

What it means for the games:

- **A point light costs about 1.4 µs per megapixel it reaches** on this GPU, and two thirds of that for the pixels
  it does not reach: every pixel still reads every light. That is what tiled culling (#78) removes.
- **The limit of 64 lights bounds the worst case**: 0.5 ms at 3440×1440 here. The GPUs of
  [ADR 0011](decisions/0011-hardware-targets.md) have about a twentieth of this one's compute power: around 4 ms
  for 64 lights reaching a whole 1080p screen, too much for the Low tier. Until culling, a scene for them keeps to
  a few dozen lights; the estimate is to confirm on the hardware.
- **The light buffer adds 4 bytes per pixel** written once and read once: the pass without lights costs about as
  much as the output.

Sprite preparation, `cargo bench -p fresnel_render --bench sprite_prepare -- --baseline main`, `main` measured just
before: a sprite carries its emission's brightness in the same 64 bytes, its tint packed into 16 bits per
component. On every worker, what a frame waits for, the change is within the noise (−6 % to +3 %); on one worker,
the work itself, 10 to 17 % more (the tint's conversion, about 6 ns a sprite). At 68 bytes, before packing the
tint, instances straddled cache lines: 4 to 15 % slower on every worker.

### Tiled light culling ([#78](https://github.com/PolyFacto/Fresnel/issues/78), December 2026)

Same machine (Intel Core i9-9900K, NVIDIA GeForce RTX 4070 Ti through Vulkan, driver 616.92, Windows 11, rustc
1.100.1, release profile with `profiling` and `dev`). Each pixel reads only the lights its tile of 32×32 pixels lists
([ADR 0044](decisions/0044-tiled-light-culling.md)). Measured with the light stress demo, `cargo run -p
fresnel_platform --example light_stress --release --features profiling,dev -- --size=<width>x<height> --measure`:
the test scene's hall at night (36 ground tiles, 11 props, 2 braziers' lights), filled with `N` sparks of 1 m range
flying between 0.2 and 2.5 m above the floor, all in view: a crowded scene, about 60 lights per tile at 1,024
sparks. Each step: 60 frames of warm-up then 300 frames, VSync off; limits raised to take every light (1,024 per
tile). 4K was measured in a window larger than the 3440×1440 screen.

GPU time of the culling plus the lighting, `render.light_culling` + `render.lighting`:

| Lights | 1280×800 | 1920×1080 | 2560×1440 | 3840×2160 |
|---|---|---|---|---|
| 256 | 0.006 + 0.027 ms | 0.011 + 0.048 ms | 0.016 + 0.077 ms | 0.033 + 0.169 ms |
| 1,024 | 0.010 + 0.056 ms | 0.018 + 0.095 ms | 0.028 + 0.143 ms | 0.057 + 0.346 ms |
| 4,096 | 0.029 + 0.191 ms | 0.050 + 0.316 ms | 0.080 + 0.487 ms | 0.167 + 1.082 ms |
| 16,384 | 0.105 + 0.732 ms | 0.176 + 1.409 ms | 0.338 + 1.760 ms | 0.908 + 2.993 ms |
| 65,536 | 0.417 + 1.686 ms | 0.870 + 3.346 ms | 1.631 + 4.908 ms | 3.029 + 9.428 ms |

At 65,536 sparks, tiles are touched by up to 3,600 to 4,900 lights and list 1,024: the lighting is capped. Without
culling (`LightCulling::is_enabled` off: every light at every pixel), `render.lighting` alone:

| Lights | 1280×800 | 1920×1080 | 2560×1440 | 3840×2160 |
|---|---|---|---|---|
| 256 | 0.339 ms | 0.728 ms | 1.268 ms | 3.078 ms |
| 1,024 | 1.274 ms | 3.018 ms | 5.226 ms | 11.155 ms |
| 4,096 | 5.090 ms | 11.393 ms | 17.920 ms | 42.961 ms |

Tile size, culling + lighting at 4,096 and 16,384 lights (the shader reads 1, 4 or 16 pixels' depth per
invocation):

| Tile | 1080p, 4,096 | 1080p, 16,384 | 4K, 4,096 | 4K, 16,384 |
|---|---|---|---|---|
| 16 px | 0.161 + 0.248 ms | 0.620 + 1.053 ms | 0.686 + 0.804 ms | 2.856 + 2.279 ms |
| **32 px** | **0.050 + 0.316 ms** | **0.176 + 1.409 ms** | **0.167 + 1.082 ms** | **0.908 + 2.993 ms** |
| 64 px | 0.026 + 0.448 ms | 0.088 + 1.784 ms | 0.065 + 1.304 ms | 0.309 + 4.701 ms |

On the CPU, the presentation system `render.lights` (gathering the lights and sorting them, brightest first, on one
core): 0.007 ms for 256 lights, 0.033 ms for 1,024, 0.13 ms for 4,096, 0.55 ms for 16,384, 2.5 ms for 65,536.

What it means for the games:

- **Culling pays off from the first lights**: at 256 lights the frame's lighting costs a tenth of what it did, at
  4,096 a thirtieth (1080p). The pass costs 0.01 ms at 1080p with nothing to light.
- **A light costs what it reaches**: the lighting's time follows the lights per pixel, not the lights on screen.
  The hall here is crowded on purpose (every spark within a 12 m hall filling the screen); a game spreading its
  lights over the screen pays less.
- **The culling costs tiles × lights**: about 5 ns per thousand tiles per light, 0.05 ms at 1080p and 0.17 ms at
  4K for 4,096 lights. GPUs of [ADR 0011](decisions/0011-hardware-targets.md), a twentieth of this one, would take
  about 1 ms for the culling and 6 ms for the lighting with 4,096 lights in a hall like this at 1080p, and about a
  third of that at 1,024: the Low preset (#81) will want around a thousand lights at most, to confirm on the
  hardware.
- **Silhouettes list the most lights**: a tile over an edge spans the depth between the prop and what lies behind
  it (the red edges of the heat map). The default 256 lights per tile overflow there first, from about 4,000
  sparks in this hall.
- The defaults (4,096 lights, 256 per tile) cost at most 0.5 ms at 1080p on this GPU in this crowded hall.

### Tonemapping ([#79](https://github.com/PolyFacto/Fresnel/issues/79), December 2026)

Same machine (Intel Core i9-9900K, NVIDIA GeForce RTX 4070 Ti through Vulkan, driver 616.92, Windows 11, rustc
1.100.1, release profile with `profiling` and `dev`). The output pass tonemaps the light buffer and dithers the
image instead of clipping it ([ADR 0045](decisions/0045-tonemapping-and-dithering.md)). Measured with the light
stress demo's series (`--measure`, 300 frames per step), reading the `render.output` zone instead of the
lighting's, on this branch and on `main` just before; the pass does not depend on the lights, so each figure is the
range over the series' eight steps.

| Window | `render.output`, `main` (clip) | `render.output`, AgX and dithering |
|---|---|---|
| 1280×720 | 0.006 to 0.008 ms | 0.012 to 0.014 ms |
| 3440×1440 | 0.074 to 0.102 ms | 0.095 to 0.124 ms |

What it means for the games:

- **Tonemapping and dithering cost 5 to 7 ns per thousand pixels** on this GPU: 0.006 ms at 1280×720, 0.025 ms
  at 3440×1440, a fixed price whatever the scene. The GPUs of [ADR 0011](decisions/0011-hardware-targets.md),
  about a twentieth of this one, would pay under 0.1 ms at 1080p, to confirm on the hardware.
- Only AgX was measured; ACES filmic runs a few instructions of the same kind.

### Bloom ([#80](https://github.com/PolyFacto/Fresnel/issues/80), December 2026)

Same machine (Intel Core i9-9900K, NVIDIA GeForce RTX 4070 Ti through Vulkan, driver 616.92, Windows 11, rustc
1.100.1, release profile with `profiling` and `dev`). The light buffer brought down to six levels and back up, then
blended in the output before tonemapping ([ADR 0046](decisions/0046-physically-based-bloom.md)). Measured with the
light stress demo's series (`cargo run -p fresnel_platform --example light_stress --release --features
profiling,dev -- --size=<width>x<height> --measure`, 300 frames per step), which times `render.bloom` and
`render.output` at every step: the bloom does not depend on the lights, so each `Half` figure is the range over the
eight steps at that resolution; `Quarter` and off are one step each (1,024 sparks).

| Window | `render.bloom`, `Half` | `render.bloom`, `Quarter` | `render.output`, bloom on | `render.output`, bloom off |
|---|---|---|---|---|
| 1280×800 | 0.040 to 0.044 ms (0.069 once) | 0.022 ms | 0.017 to 0.020 ms | 0.013 ms |
| 1920×1080 | 0.059 to 0.071 ms | 0.027 ms | 0.033 to 0.036 ms | 0.025 ms |
| 3840×2160 | 0.179 to 0.228 ms | 0.067 ms | 0.132 to 0.160 ms | 0.095 ms |

Along the way: the output's blending first read the bloom with a nine-sample tent filter, 0.034 to 0.036 ms at
1280×800 against 0.017 to 0.019 ms with the four samples kept; the first step weighting boxes of four samples
against fireflies (Jimenez's way) instead of each texel cost 0.044 to 0.064 ms at 1080p and 0.131 to 0.154 ms at
4K, but let a highlight thinner than a pixel flicker
([ADR 0046](decisions/0046-physically-based-bloom.md#rejected-alternatives)).

What it means for the games:

- **The bloom costs about 0.065 ms at 1080p and 0.2 ms at 4K at `Half`**, plus 0.01 and 0.05 ms of blending in the
  output: a fixed price whatever the scene. The GPUs of [ADR 0011](decisions/0011-hardware-targets.md), about a
  twentieth of this one, would pay around 1.5 ms at 1080p, to confirm on the hardware.
- **`Quarter` costs less than half at 1080p and a third at 4K**, for a glow without its tightest edge: the Low
  preset's choice (#81), around 0.7 ms at 1080p on those GPUs with the blending.
- Off, the bloom costs nothing: no pass runs, the output reads no level.

### Anti-aliasing ([#91](https://github.com/PolyFacto/Fresnel/issues/91), December 2026)

Same machine and series as the bloom's: the light stress demo times `render.anti_aliasing` at every step, with
SMAA at the eight steps of lights and bloom (each SMAA figure is the range over them: the smoothing does not depend
on the lights), then FXAA and off once each (1,024 sparks, bloom at `Half`). The output then writes into the
anti-aliasing's image instead of the surface, at the same cost (`render.output` 0.030 ms with SMAA, 0.032 ms off,
at 1080p). The test content is rendered at 128 pixels per meter.

| Window | `render.anti_aliasing`, SMAA | `render.anti_aliasing`, FXAA | Memory, SMAA | Memory, FXAA |
|---|---|---|---|---|
| 1280×800 | 0.042 to 0.045 ms | 0.024 ms | 10 MB | 4 MB |
| 1920×1080 | 0.074 to 0.089 ms | 0.046 ms | 21 MB | 8 MB |
| 3840×2160 | 0.27 to 0.32 ms (0.39 once) | 0.23 ms | 83 MB | 33 MB |

Memory: the encoded image (4 bytes a pixel) for both; SMAA adds its edges (2 bytes a pixel), its blending weights
(4 bytes a pixel) and its lookup textures (176 KiB).

Along the way: specular anti-aliasing (Tokuyoshi and Kaplanyan's widening of the roughness, in the G-buffer pass)
cost nothing measurable, and an edge anti-aliasing from the sprites' coverage, recorded in the G-buffer, cost
0.047 ms at 1080p and 0.25 ms at 4K; both were turned down for how they looked
([ADR 0047](decisions/0047-anti-aliasing.md#rejected-alternatives)).

What it means for the games:

- **SMAA costs about 0.08 ms at 1080p and 0.3 ms at 4K**, a fixed price whatever the scene. The GPUs of
  [ADR 0011](decisions/0011-hardware-targets.md), about a twentieth of this one, would pay around 1.5 ms at 1080p,
  to confirm on the hardware.
- **FXAA costs about 60 % of SMAA at 1080p**, around 0.9 ms on those GPUs: the Low preset's choice (#81), for a
  slightly softer image.
- Off, the anti-aliasing costs nothing: no pass runs, no image is made.

### Sprite mipmaps ([#92](https://github.com/PolyFacto/Fresnel/issues/92), December 2026)

Same machine and series as the anti-aliasing's (light stress demo, `--measure`, 300 frames per step), which times
`render.gbuffer` at every step: the G-buffer pass does not depend on the lights, so each figure is the range over
the twelve steps. Before: `main` with the test content packed without mipmaps; after: packed with three levels
([ADR 0048](decisions/0048-sprite-mipmaps.md)), at the default `MipmapBias` (0). The test content is rendered at 128
pixels per meter.

| Window | `render.gbuffer`, before | `render.gbuffer`, with mipmaps |
|---|---|---|
| 1280×800 | 0.020 to 0.022 ms | 0.021 to 0.023 ms |
| 1920×1080 | 0.043 to 0.051 ms | 0.044 to 0.054 ms |
| 3840×2160 | 0.164 to 0.205 ms | 0.163 to 0.201 ms |

GPU memory of the packed sprites (every layer of their pages, as the `.ftex` files hold them):

| Sprite | Before | With mipmaps |
|---|---|---|
| `ground` | 2.81 MiB | 3.92 MiB (+40%) |
| `pillar` | 2.38 MiB | 3.35 MiB (+40%) |
| `brazier` | 0.69 MiB | 1.02 MiB (+48%) |
| `ball` | 0.59 MiB | 0.87 MiB (+47%) |
| `barrel` | 0.48 MiB | 0.70 MiB (+46%) |
| `test_model` (320 frames) | 28.82 MiB | 42.84 MiB (+49%) |
| All | 35.77 MiB | 52.70 MiB (+47%) |

The levels add 31% (a quarter, then a sixteenth); the rest is the wider gutters (8 pixels between frames instead of
1) and pages rounded to 16 pixels. Packing the test model takes 28 s instead of 18 s (release build, 45 s from frames
rendered twice as large, below); filling the
whole page's empty space instead of 4 pixels around the model took 36 s, BC7 encoding the empty space.

What it means for the games:

- **Mipmaps cost the GPU nothing measurable**: trilinear filtering reads two levels, but the smaller one is small
  and stays in the caches.
- **Sprites take about half more GPU memory.** A game whose sprites would not fit the Steam Deck's budget can give
  fewer levels to sprites always seen up close, through per-asset pack settings
  ([issue #73](https://github.com/PolyFacto/Fresnel/issues/73)); fewer directions remain the larger lever.

### Supersampled sprite renders ([#92](https://github.com/PolyFacto/Fresnel/issues/92), December 2026)

Sprites rendered twice as large and reduced by the packer ([ADR 0049](decisions/0049-supersampled-sprite-renders.md)),
on the same machine (Blender 4.5, Cycles on the CPU, i9-9900K), at 128 pixels per meter:

| Step | At the packed size | Twice as large |
|---|---|---|
| Rendering the ball (8 frames) | 4 s | 10 s |
| Rendering the pillar (8 frames) | 17 s | 44 s |
| Rendering the test model (320 frames) | 262 s | 661 s |
| Packing the test model (release build) | 28 s | 45 s |

Rendering takes about 2.5 times longer: four times the pixels at a quarter of the samples each, the rest spent
writing and reading images four times larger (which take four times the disk). The packed sprites are the same size:
GPU memory and `render.gbuffer` do not change. Packing quality is kept (the test model's albedo 52.3 dB, no pixel
changing coverage).

How much a texel-wide detail pulses as the camera moves less than a pixel: the variation of the lit floor's fine
detail over eight sub-pixel offsets, at one texel per pixel (the 1440p case, where mipmaps are not read), simulated
from the floor's normals:

| Floor's normals | Pulse | Fine detail kept |
|---|---|---|
| Rendered at the packed size | 100% | 100% |
| Rendered twice as large, averaged 2 × 2 (chosen) | 75% | 66% |
| Rendered twice as large, a softer 4 × 4 filter | 58% | 51% |

What it means for the games:

- **Sprites shimmer a quarter less, at no cost in the game**: only rendering and packing take longer.
- **No filter of the sprites alone stops the pulse** of detail drawn at a texel per pixel with a camera moving less
  than a pixel: a softer one blurs the still image for little gain. Modern engines hide it with temporal
  anti-aliasing ([issue #94](https://github.com/PolyFacto/Fresnel/issues/94)), the next step; polished metal's
  highlights wait for specular anti-aliasing ([issue #95](https://github.com/PolyFacto/Fresnel/issues/95)).

### Temporal anti-aliasing ([#94](https://github.com/PolyFacto/Fresnel/issues/94), December 2026)

Same machine and series as the anti-aliasing's (light stress demo, `--measure`, 300 frames per step), which now
also measures TAA once (1,024 sparks, bloom at `Half`), timing `render.taa`. `render.gbuffer` is the range over the
thirteen steps: the G-buffer's normal target, widened to half floats to hold the motion, is written with every
anti-aliasing, TAA or not. The test content is rendered at 128 pixels per meter.

| Window | `render.taa` | `render.anti_aliasing`, SMAA | `render.gbuffer`, before ([#92](#sprite-mipmaps-92-december-2026)) | `render.gbuffer`, with the motion | Memory, TAA |
|---|---|---|---|---|---|
| 1280×800 | 0.047 ms | 0.040 to 0.044 ms | 0.021 to 0.023 ms | 0.024 to 0.026 ms | 20 MB |
| 1920×1080 | 0.094 ms | 0.072 to 0.102 ms | 0.044 to 0.054 ms | 0.049 to 0.055 ms | 41 MB |
| 3840×2160 | 0.49 ms | 0.31 to 0.35 ms | 0.163 to 0.201 ms | 0.196 to 0.247 ms | 166 MB |

Memory: the frame's light (4 bytes a pixel) and two histories (8 bytes a pixel each); the G-buffer's 4 more bytes a
pixel (8 MB at 1080p) are paid with every anti-aliasing. The lighting, the bloom and the output cost the same with
TAA as without: the lighting draws into the TAA's image instead of the light buffer.

Preparing the sprites, each now carrying its motion since the previous frame (76 bytes instead of 64 for the GPU),
with every anti-aliasing: `cargo bench -p fresnel_render --bench sprite_prepare` against `main` (`--baseline main`),
same machine as M1.

| Sprites | Still, 1 worker | Still, 16 workers | Animated, 1 worker | Animated, 16 workers |
|---|---|---|---|---|
| 10,000 | 0.407 → 0.478 ms (+15 %) | 0.304 → 0.318 ms (+5 %) | 0.694 → 0.746 ms (+8 %) | 0.368 → 0.427 ms (+17 %) |
| 100,000 | 5.58 → 6.31 ms (+13 %) | 3.61 → 3.69 ms (within the noise) | 8.41 → 9.01 ms (+7 %) | 5.00 → 5.25 ms (+5 %) |

The motion costs a subtraction and a multiplication a sprite; the rest is copying a fifth more bytes when the
sprites are put in order and sent to the GPU.

What it means for the games:

- **TAA, the default ([ADR 0050](decisions/0050-temporal-anti-aliasing.md)), costs about 0.09 ms at 1080p and
  0.5 ms at 4K**, a little more than SMAA (×1.3 at 1080p, ×1.5 at 4K),
  plus the G-buffer's motion (a few hundredths of a millisecond at 1080p). On the GPUs of
  [ADR 0011](decisions/0011-hardware-targets.md), about a twentieth of this one, around 2 ms at 1080p, to confirm
  on the hardware.
- **Its memory matters more than its time**: 41 MB at 1080p, 166 MB at 4K, where SMAA takes 21 MB and 83 MB.
- **The Low preset keeps FXAA** (#81): TAA costs about twice as much, in time and memory.
- **Sprites cost 5 to 15 % more to prepare**, TAA or not: a few hundredths of a millisecond at 10,000 sprites.

### Temporal anti-aliasing's steadiness ([#228](https://github.com/PolyFacto/Fresnel/issues/228), December 2026)

A still picture pulsed along contrasted edges with TAA; its resolve now filters the frame's light around each
pixel's center, blends a twentieth of it instead of a tenth, and clips the history to a wider box
([ADR 0050](decisions/0050-temporal-anti-aliasing.md#amendment-2026-12-14-issue-228)).

**Steadiness**, same machine, 2026-12-14: the light test's view 11 (every light under the low sun), no shadows,
1280 × 720, 32 frames captured 7 frames apart, the camera still or panning a pixel between two captures
(`cargo run -p fresnel_platform --example light_test --release --features dev,profiling -- --capture-run=11
--no-shadows [--pan-px=1] [--anti-aliasing=off]`, then `cargo run -p fresnel_tools --release -- steadiness
target/light_test/run [--pan-px 1]`; [how it works](architecture/rendering.md#steadiness)). Luma in levels of 255.

| | Pixels varying by 4 levels or more | By 8 or more | By 16 or more | Mean deviation | Least steady pixel's deviation |
|---|---|---|---|---|---|
| Still, no anti-aliasing | 0.00 % | 0.00 % | 0.00 % | 0.00 | 0.0 |
| Still, TAA before | 2.36 % | 0.49 % | 0.06 % | 0.19 | 18.0 |
| Still, TAA after | 0.22 % | 0.06 % | 0.01 % | 0.04 | 15.9 |
| Panning, TAA before | 6.78 % | 1.63 % | 0.31 % | 0.59 | 21.0 |
| Panning, TAA after | 2.66 % | 0.64 % | 0.15 % | 0.52 | 29.2 |

**Sharpness**: the mean difference between neighboring pixels of the still frame, in levels of 255, is 8.36 without
anti-aliasing, 7.11 with TAA before and 6.82 after: 4 % softer.

**Cost**: `render.taa` in the light stress demo's series (`cargo run -p fresnel_platform --example light_stress
--release --features profiling,dev -- --size=<width>x<height> --measure`, 1,024 sparks, bloom at `Half`), two
series before and two after.

| Window | `render.taa`, before | `render.taa`, after |
|---|---|---|
| 1280×800 | 0.047 and 0.048 ms | 0.048 and 0.048 ms |
| 1920×1080 | 0.100 and 0.098 ms | 0.099 ms (one series of three at 0.146 ms, its whole frame slower: left out) |
| 3840×2160 | 0.475 and 0.482 ms | 0.506 and 0.488 ms |

What it means for the games:

- **A still picture no longer pulses**: ten times fewer pixels vary visibly, and those left are a few pixels on the
  sharpest edges.
- **A slowly panning picture shimmers 2.5 times less**, but still does: 2.7 % of its pixels, where a still one has
  0.2 %. The detail inside sprites drawn at a texel per pixel is the rest
  ([Supersampled sprite renders](#supersampled-sprite-renders-92-december-2026)).
- **It costs nothing measurable up to 1080p, and about 3 % of the pass at 4K** (0.02 ms): the same texels are read.
- **The picture is 4 % softer**, and what changes without moving takes about twenty frames to show in full instead
  of ten: trails are judged by eye in the test scene and the showcase.

### Shadows' steadiness ([#229](https://github.com/PolyFacto/Fresnel/issues/229), December 2026)

The review of 2026-12-14 found that shadows leave pixels varying along silhouettes as the camera pans. Measured,
explained, and left as it is: nothing in the renderer changed
([ADR 0053](decisions/0053-shadow-pass.md#amendment-2026-12-14-issue-229)).

**Steadiness**, same machine, 2026-12-14: the light test's view 11 (every light under the low sun), 1280 × 720, 32
frames captured 7 frames apart (`cargo run -p fresnel_platform --example light_test --release --features
dev,profiling -- --capture-run=11 --preset=<preset> [--pan-px=1] [--anti-aliasing=off] [--no-shadows]`, then
`cargo run -p fresnel_tools --release -- steadiness target/light_test/run [--pan-px 1]`;
[how it works](architecture/rendering.md#steadiness)). The share of the pixels whose luma varies by 4 levels of 255
or more, then by 16 or more.

| No anti-aliasing | Still | Panning a pixel between two captures | Panning two pixels |
|---|---|---|---|
| No shadows | 0.00 % | 0.01 %, 0.00 % | 0.01 %, 0.00 % |
| Low (half resolution, 8 steps) | 0.01 %, 0.00 % | 0.75 %, 0.02 % | |
| Medium (half, 12 steps) | 0.01 %, 0.00 % | 0.97 %, 0.02 % | |
| High (half, 16 steps) | 0.02 %, 0.00 % | 0.98 %, 0.02 % | 0.08 %, 0.00 % |
| Ultra (full, 24 steps) | 0.03 %, 0.00 % | 0.07 %, 0.00 % | |
| High's shadows at full resolution (tried) | 0.01 %, 0.00 % | 0.04 %, 0.00 % | |

| Temporal anti-aliasing, panning a pixel | By 4 levels or more | By 16 or more |
|---|---|---|
| No shadows | 2.66 % | 0.15 % |
| Shadows at half resolution (Medium's, with TAA) | 2.04 % | 0.15 % |
| Shadows at full resolution (High's, tried) | 1.78 % | 0.13 % |

- **The half resolution is the cause, not the history**: the pixels vary at half resolution only, and only when
  the grid of the shadows moves across the picture; panning two pixels between two captures, which leaves the grid
  where it was, they do not. 99 % of the pixels varying flip between two values, one for odd captures and one for
  even ones, without noise from a frame to the next (0.7 level within each); the history loses nothing there.
- **Where**: the pixel or two beside a silhouette or a crease, some by 13 levels (a wall beside a pillar), a few
  by 60 (the floor between the test model's arm and its body). Turning off in turn what a pixel of the shadows
  finds: the march across the screen and the hidden layer change nothing (0.92 % and 0.98 %); the meshes' shadow
  map of the directional light alone, and counting surfaces facing away from a light as lit, bring it to 0.6 %
  each. Each is found at one point and with one normal for 2 × 2 pixels.
- **Reading the shadows more strictly does not help**: weighing the four pixels of the shadows by their normals
  too when bringing them to the screen (`shadow_mask.wgsl`), 1.24 % and 0.06 % at Medium, worse: with fewer
  pixels of the shadows to blend, a pixel of the screen reads its shadows farther from where it stands. Looking
  farther where none of the four shows the pixel's surface changed nothing: 3 % of the pixels varying are read so.
- **Under the temporal anti-aliasing it does not show in the measure**: the resolve's own shimmer while panning
  covers it, and the picture varies less with shadows than without, being darker.

**Cost of full resolution at High** (tried, not kept), the shadows bench's series (`cargo run -p fresnel_platform
--example shadows --release --features dev,profiling -- --size=<width>x<height> --measure`), one series each, in
milliseconds:

| Resolution | `render.shadows`, High at half → at full | GPU frame | Ultra's `render.shadows` |
|---|---|---|---|
| 1920×1080 | 0.355 → 1.417 | 1.018 → 2.002 | 1.329 and 1.481 |
| 3840×2160 | 1.301 → 4.975 | 3.547 → 7.050 | 5.608 and 5.599 |

What it means for the games:

- **With a still camera, shadows are steady at every preset.** With a moving one and no temporal anti-aliasing
  (Low, Medium, or a player turning it off), a thin line beside silhouettes shimmers: 1 % of the picture, mostly by
  less than 8 levels.
- **Full resolution removes it, for four times the shadows' cost**: twice the whole GPU frame of this bench at
  High, for a gain the temporal anti-aliasing High comes with hides. High stays at half resolution; a player who
  wants it sets the shadows' resolution to `Full`, or takes Ultra.
- **Fixing it at half resolution** means moving the grid of the shadows from frame to frame and letting the
  history average its positions ([issue #239](https://github.com/PolyFacto/Fresnel/issues/239)): to do
  if it shows in a game.

### Quality presets ([#81](https://github.com/PolyFacto/Fresnel/issues/81), December 2026)

Same machine (Intel Core i9-9900K, NVIDIA GeForce RTX 4070 Ti through Vulkan, driver 616.92, Windows 11, rustc
1.100.1, release profile with `profiling` and `dev`). Each preset of
[ADR 0051](decisions/0051-quality-presets.md) in the showcase demo, `cargo run -p fresnel_platform --example showcase
--release --features dev,profiling -- --size=<width>x<height> --measure`: the test model walking a round of the dark
nave (112 ground tiles, 25 props, 4 flickering braziers) and firing two orbs a second, each a point light, the camera
following it; about 8 point lights in view. After 5 s of settling, each preset is measured over one lap of the round
(21.6 s), so that each sees the same stretches of the nave and the same orbs; VSync off. The test content is
rendered at 128 pixels per meter. Times per frame, in milliseconds; "Frame" is the frame's real duration, bound by
the CPU here.

| Resolution | Preset | Frame | FPS | `render.gbuffer` | `render.light_culling` | `render.lighting` | `render.taa` or `render.anti_aliasing` | `render.bloom` | `render.output` | GPU frame |
|---|---|---|---|---|---|---|---|---|---|---|
| 1280×800 | Low | 0.53 | 1,884 | 0.052 | 0.008 | 0.029 | 0.026 | 0.023 | 0.015 | 0.174 |
| 1280×800 | Medium | 0.58 | 1,730 | 0.052 | 0.008 | 0.029 | 0.047 | 0.040 | 0.015 | 0.212 |
| 1280×800 | High | 0.56 | 1,781 | 0.052 | 0.008 | 0.029 | 0.047 | 0.042 | 0.016 | 0.218 |
| 1280×800 | Ultra | 0.62 | 1,604 | 0.052 | 0.008 | 0.029 | 0.047 | 0.042 | 0.017 | 0.218 |
| 1920×1080 | Low | 0.60 | 1,664 | 0.137 | 0.014 | 0.075 | 0.056 | 0.035 | 0.032 | 0.389 |
| 1920×1080 | Medium | 0.69 | 1,442 | 0.147 | 0.019 | 0.065 | 0.093 | 0.071 | 0.033 | 0.475 |
| 1920×1080 | High | 0.71 | 1,407 | 0.121 | 0.015 | 0.060 | 0.099 | 0.064 | 0.035 | 0.440 |
| 1920×1080 | Ultra | 0.71 | 1,404 | 0.111 | 0.014 | 0.059 | 0.098 | 0.061 | 0.036 | 0.410 |
| 2560×1440 | Low | 0.90 | 1,114 | 0.201 | 0.024 | 0.111 | 0.167 | 0.045 | 0.060 | 0.644 |
| 2560×1440 | Medium | 1.12 | 896 | 0.261 | 0.033 | 0.133 | 0.228 | 0.179 | 0.071 | 0.981 |
| 2560×1440 | High | 1.18 | 845 | 0.274 | 0.039 | 0.163 | 0.287 | 0.156 | 0.064 | 1.086 |
| 2560×1440 | Ultra | 1.19 | 843 | 0.275 | 0.039 | 0.167 | 0.285 | 0.158 | 0.065 | 1.086 |
| 3840×2160 | Low | 1.85 | 542 | 0.649 | 0.109 | 0.378 | 0.229 | 0.108 | 0.169 | 1.744 |
| 3840×2160 | Medium | 2.10 | 476 | 0.683 | 0.096 | 0.374 | 0.365 | 0.280 | 0.152 | 2.029 |
| 3840×2160 | High | 2.35 | 425 | 0.698 | 0.095 | 0.392 | 0.577 | 0.236 | 0.163 | 2.267 |
| 3840×2160 | Ultra | 2.37 | 422 | 0.693 | 0.098 | 0.395 | 0.589 | 0.239 | 0.164 | 2.281 |

Passes doing the same work in two presets (the G-buffer, the lighting) differ by up to 30 % between runs at 1080p
and 1440p: the GPU, barely loaded, changes its clocks. A first series measuring 1,200 frames per preset instead of a
lap (under a second at these rates, a different stretch of the nave each) differed by up to 50 %.

GPU memory of each preset's options, besides what every preset pays (the G-buffer, 24 bytes a pixel, and the light
buffer, 4): the anti-aliasing's images ([#91](#anti-aliasing-91-december-2026),
[#94](#temporal-anti-aliasing-94-december-2026)), the bloom's levels and the tiles' lists.

| Preset | 1080p | 4K |
|---|---|---|
| Low (FXAA 8 MB, bloom at a quarter 0.7 MB, 64 lights a tile 0.5 MB) | 9 MB | 38 MB |
| Medium (SMAA 21 MB, bloom at half 2.8 MB, 128 a tile 1 MB) | 25 MB | 98 MB |
| High (TAA 41 MB, bloom at half 2.8 MB, 256 a tile 2.1 MB) | 46 MB | 185 MB |
| Ultra (TAA 41 MB, bloom at half 2.8 MB, 512 a tile 4.2 MB) | 48 MB | 194 MB |

The light buffer in half floats instead of 11- and 10-bit floats, a candidate option for Ultra, was compared on the
test scene at night (bloom, TAA): 0.9 of 255 apart on average in red and green, 1.4 in blue, nothing visible; it was
left out ([ADR 0051](decisions/0051-quality-presets.md)).

What it means for the games:

- **Every preset costs under 0.5 ms of GPU at 1080p and 2.3 ms at 4K** on this GPU, in a scene lit like a game's:
  at 1080p and below, the frame is bound by the CPU (0.5 to 0.7 ms), not the GPU.
- **Low saves a tenth of the GPU's time at 1080p and a quarter at 4K**, most of it from FXAA and the bloom at a
  quarter, and four fifths of the options' memory: 9 MB against 46 MB at 1080p.
- **The minimum tier is well within 60 FPS**: GPUs of GTX 1050 Ti class, about a twentieth of this one, would take
  around 8 ms at 1080p at Low (9 ms at High), the Steam Deck around 3.5 ms at 1280×800. To confirm on the hardware
  ([issue #105](https://github.com/PolyFacto/Fresnel/issues/105)); shadows (M5) will take a large share of what is
  left.
- **Medium can cost more than High at 1080p** in these figures: SMAA and TAA cost about the same, and the noise of
  the G-buffer pass is larger than the difference.

### Screen-space shadows ([#82](https://github.com/PolyFacto/Fresnel/issues/82), December 2026)

Same machine (Intel Core i9-9900K, NVIDIA GeForce RTX 4070 Ti through Vulkan, Windows 11, release profile with
`profiling` and `dev`). The prototype of [ADR 0052](decisions/0052-screen-space-shadows.md), inside the lighting
pass, in the shadows demo, `cargo run -p fresnel_platform --example shadows --release --features dev,profiling --
--size=<width>x<height> --measure`: a floor of 64 tiles, 7 casters, the test model walking, a sun 30° high casting
6 m shadows, and the lamp and the brazier's fire, point lights casting shadows; High preset (TAA). After 3 s of
settling, each count of steps is measured over 600 frames (after 120 of warm-up); VSync off. Times per frame, in
milliseconds.

| Resolution | Shadows | Frame | FPS | `render.gbuffer` | `render.light_culling` | `render.lighting` | `render.taa` | `render.bloom` | `render.output` | GPU frame |
|---|---|---|---|---|---|---|---|---|---|---|
| 1920×1080 | off | 0.65 | 1,538 | 0.098 | 0.013 | 0.051 | 0.111 | 0.060 | 0.033 | 0.390 |
| 1920×1080 | 8 steps | 1.15 | 869 | 0.097 | 0.013 | 0.543 | 0.099 | 0.111 | 0.033 | 0.930 |
| 1920×1080 | 16 steps | 1.24 | 809 | 0.101 | 0.029 | 0.613 | 0.120 | 0.105 | 0.035 | 1.096 |
| 1920×1080 | 24 steps | 1.29 | 774 | 0.151 | 0.014 | 0.652 | 0.108 | 0.061 | 0.037 | 1.161 |
| 1920×1080 | 32 steps | 1.35 | 743 | 0.157 | 0.022 | 0.683 | 0.130 | 0.078 | 0.033 | 1.176 |
| 1920×1080 | 64 steps | 1.61 | 619 | 0.098 | 0.013 | 0.840 | 0.175 | 0.061 | 0.033 | 1.473 |
| 3840×2160 | off | 2.08 | 480 | 0.488 | 0.076 | 0.336 | 0.585 | 0.235 | 0.151 | 1.929 |
| 3840×2160 | 8 steps | 4.55 | 220 | 0.582 | 0.058 | 2.975 | 0.424 | 0.191 | 0.149 | 4.412 |
| 3840×2160 | 16 steps | 5.58 | 179 | 0.460 | 0.084 | 4.090 | 0.453 | 0.186 | 0.126 | 5.447 |
| 3840×2160 | 24 steps | 6.18 | 162 | 0.399 | 0.058 | 4.773 | 0.438 | 0.182 | 0.135 | 6.023 |
| 3840×2160 | 32 steps | 6.49 | 154 | 0.367 | 0.056 | 5.198 | 0.441 | 0.183 | 0.197 | 6.468 |
| 3840×2160 | 64 steps | 7.18 | 139 | 0.511 | 0.066 | 5.741 | 0.463 | 0.200 | 0.134 | 7.160 |

Variants measured once, in the same series, at 24 steps:

| Variant | `render.lighting`, 1080p | 4K |
|---|---|---|
| As above: each sprite's own thickness, a noise per pixel | 0.65 | 4.77 |
| One thickness for every sprite (no read of the ORM target) | 0.44 | 2.34 |
| The same noise for every pixel, changing each frame | 0.43 | — |

What it means for the games:

- **The shadows cost far more than the rest of the lighting**: 0.6 ms at 1080p and 4.4 ms at 4K for 24 steps, the
  GPU frame tripled. On GPUs of GTX 1050 Ti class, about a twentieth of this one, that would be around 12 ms at
  1080p: **too much for the Low preset as it is**.
- **The steps are not what costs**: 8 steps already cost most of 64. What costs is where they read: the noise sends
  neighboring pixels tens of pixels apart, and the GPU's texture caches miss. Without a noise per pixel, 8 steps
  cost 0.10 ms instead of 0.49 ms at 1080p, but the shadows show as rows of copies, which the temporal
  anti-aliasing does not blend: the noise per pixel stays.
- **Reading each sprite's thickness doubles the cost at 4K** (a second texture read at every point): a single
  texture holding the depth and the thickness, at half the resolution, read once per point, and the shadows found
  at half the resolution, should bring the Low preset near 2 ms on the minimum tier, to measure
  ([issue #83](https://github.com/PolyFacto/Fresnel/issues/83)).
- **Sprite renders take 3 to 5 % longer** for the back depth layer (the pillar 45.3 s then 46.7 s), and packed
  sprites half a byte more per pixel (9 %).

### Shadow pass ([#83](https://github.com/PolyFacto/Fresnel/issues/83), December 2026)

Same machine (Intel Core i9-9900K, NVIDIA GeForce RTX 4070 Ti through Vulkan, Windows 11, release profile with
`profiling` and `dev`). The shadow pass of [ADR 0053](decisions/0053-shadow-pass.md), each preset's shadows; the
rest of the frame at High (TAA) in the shadows bench, at each preset in the showcase. Times per frame, in
milliseconds; `render.shadows` is the five passes together (six since
[#108](#hidden-layer-108-december-2026)), the lighting reads their result.

The shadows bench, `cargo run -p fresnel_platform --example shadows --release --features dev,profiling --
--size=<width>x<height> --measure` (the scene of [#82](#screen-space-shadows-82-december-2026): a sun and two point
lights casting shadows, 3 channels used), 600 frames per case after 120 of warm-up:

| Resolution | Shadows | Frame | FPS | `render.gbuffer` | `render.light_culling` | `render.shadows` | `render.lighting` | `render.taa` | `render.bloom` | `render.output` | GPU frame |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 1920×1080 | off | 0.62 | 1,616 | 0.098 | 0.013 | 0 | 0.051 | 0.101 | 0.060 | 0.033 | 0.380 |
| 1920×1080 | Low: half, 8 steps, 2 lights | 0.80 | 1,243 | 0.098 | 0.014 | 0.141 | 0.062 | 0.114 | 0.151 | 0.034 | 0.658 |
| 1920×1080 | Medium: half, 12 steps, 3 lights | 0.82 | 1,223 | 0.098 | 0.014 | 0.155 | 0.062 | 0.119 | 0.101 | 0.034 | 0.676 |
| 1920×1080 | High: half, 16 steps, 4 lights | 0.84 | 1,197 | 0.098 | 0.014 | 0.163 | 0.073 | 0.098 | 0.062 | 0.034 | 0.684 |
| 1920×1080 | Ultra: full, 24 steps, 4 lights | 1.52 | 659 | 0.098 | 0.014 | 0.803 | 0.089 | 0.103 | 0.069 | 0.034 | 1.385 |
| 3840×2160 | off | 1.76 | 567 | 0.646 | 0.122 | 0 | 0.367 | 0.229 | 0.118 | 0.182 | 1.725 |
| 3840×2160 | Low | 2.58 | 388 | 0.719 | 0.067 | 0.870 | 0.393 | 0.270 | 0.077 | 0.112 | 2.553 |
| 3840×2160 | Medium | 2.67 | 374 | 0.694 | 0.082 | 0.982 | 0.402 | 0.251 | 0.070 | 0.120 | 2.644 |
| 3840×2160 | High | 2.76 | 363 | 0.653 | 0.068 | 1.016 | 0.452 | 0.254 | 0.073 | 0.141 | 2.731 |
| 3840×2160 | Ultra | 6.30 | 159 | 0.551 | 0.121 | 4.786 | 0.338 | 0.194 | 0.076 | 0.120 | 6.252 |

The showcase, as for [#81](#quality-presets-81-december-2026) (the nave lit by 4 flickering braziers casting
shadows and a faint moon, about 8 point lights in view, each preset over a lap of the autopilot's round); its orbs
cast no shadows:

| Resolution | Preset | Frame | FPS | `render.gbuffer` | `render.light_culling` | `render.shadows` | `render.lighting` | `render.taa` or `render.anti_aliasing` | `render.bloom` | `render.output` | GPU frame |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 1920×1080 | Low | 0.79 | 1,261 | 0.121 | 0.015 | 0.158 | 0.125 | 0.069 | 0.049 | 0.039 | 0.676 |
| 1920×1080 | Medium | 0.91 | 1,101 | 0.132 | 0.027 | 0.186 | 0.090 | 0.126 | 0.120 | 0.037 | 0.817 |
| 1920×1080 | High | 0.96 | 1,044 | 0.156 | 0.017 | 0.220 | 0.112 | 0.132 | 0.099 | 0.040 | 0.884 |
| 1920×1080 | Ultra | 1.57 | 637 | 0.119 | 0.017 | 0.856 | 0.103 | 0.147 | 0.079 | 0.037 | 1.485 |
| 3840×2160 | Low | 2.39 | 419 | 0.534 | 0.075 | 0.705 | 0.449 | 0.233 | 0.088 | 0.136 | 2.294 |
| 3840×2160 | Medium | 2.62 | 381 | 0.521 | 0.102 | 0.746 | 0.422 | 0.346 | 0.229 | 0.140 | 2.584 |
| 3840×2160 | High | 2.94 | 340 | 0.465 | 0.069 | 1.048 | 0.358 | 0.519 | 0.257 | 0.139 | 2.915 |
| 3840×2160 | Ultra | 5.47 | 183 | 0.484 | 0.073 | 3.629 | 0.425 | 0.461 | 0.190 | 0.129 | 5.442 |

The GPU, barely loaded, changes its clocks between runs: in the showcase's 1080p run the G-buffer pass, which the
shadows do not change, took 0.12 to 0.16 ms, against 0.10 to 0.12 ms for [#81](#quality-presets-81-december-2026);
its shadows' times are high by as much. Each pass at High, 1080p, in the bench, timed one by one for this measure:
depth 0.030, march 0.071, temporal 0.041, blur along the rows 0.015, along the columns 0.014 (0.171 in all).
Variants measured on the way, at High, 1080p, in the bench:

| Variant | `render.shadows` + what the lighting adds |
|---|---|
| A sixth pass bringing the shadows to the screen's resolution, the lighting reading its image | 0.183 + 0.044 |
| Brought to the screen by the lighting itself, weighing the depth and the normal | 0.151 + 0.033 |
| By the depth alone | 0.151 + 0.013 |
| Besides, the history clamped over 5 × 5 pixels instead of 3 × 3, and the steps towards point lights crowded at both ends (against mottled shadows) | temporal 0.028 → 0.041 |
| As kept: besides, the blur reaching 3 pixels instead of 2, and a twentieth of the frame in the history instead of a tenth (against flickering soft edges without TAA) | blur 0.022 → 0.029 |

GPU memory: 52 bytes per pixel of the shadows, 27 MB at 1080p and 108 MB at 4K at half resolution (Low to High),
108 MB and 431 MB at full resolution (Ultra).

What it means for the games:

- **The shadows cost a quarter of what the prototype did** at 1080p, for 4 lights instead of 3 and without grain:
  0.14 to 0.17 ms from Low to High (0.6 ms for 24 steps in the prototype), 0.7 to 1 ms at 4K (4.4 ms).
- **The steps and the lights cost little at half resolution**: Low and High differ by 0.02 ms at 1080p. What costs
  is fixed: the depth, the temporal and the blur passes are about two thirds of Low.
- **The minimum tier misses the target**: at Low, about 3 ms of shadows at 1080p on GPUs of GTX 1050 Ti class (a
  twentieth of this one), for the 2 ms aimed at, the price of steady soft edges without TAA; the whole frame
  around 11 ms (8 ms before the shadows): well within 60 FPS. To confirm on the hardware
  ([issue #105](https://github.com/PolyFacto/Fresnel/issues/105)).
- **Full resolution (Ultra) costs four to five times as much** (0.6 to 0.8 ms at 1080p, 3.7 to 4.7 ms at 4K) and
  four times the memory, for shadows sharper on details thinner than two pixels.

### Hidden layer ([#108](https://github.com/PolyFacto/Fresnel/issues/108), December 2026)

Same machine and builds as [#83](#shadow-pass-83-december-2026). The hidden layer of
[ADR 0054](decisions/0054-shadows-of-hidden-casters.md): a sixth pass of the shadows drawing the sprites again at
their resolution, and the march reading it behind what the screen shows. Measured against the code before it
(`main` at #109), each in the same series. `render.shadows` is now the six passes together.

The shadows bench, as for #83, 1080p: the runs where the G-buffer pass took its usual 0.098 ms (two before, three
after, which agreed within 0.003 ms; the GPU, barely loaded, lowers its clocks in some runs, where every pass takes
up to half as long again):

| Shadows | `render.shadows` before | after | Added |
|---|---|---|---|
| Low: half, 8 steps, 2 lights | 0.140 | 0.154 | +0.014 |
| Medium: half, 12 steps, 3 lights | 0.156 | 0.170 | +0.014 |
| High: half, 16 steps, 4 lights | 0.162 | 0.180 | +0.018 |
| Ultra: full, 24 steps, 4 lights | 0.79 to 0.84 | 0.89 to 1.0 | +0.1 to 0.15 |

At 4K, one run each: Low 1.06 → 1.16, Medium 1.16 → 1.27, High 1.22 → 1.28, Ultra 4.74 → 5.01 ms.

The showcase, as for #81 (one lap per preset, one run each, the clocks moving between them: the G-buffer pass took
0.11 to 0.15 ms):

| Resolution | Preset | `render.shadows` before | after |
|---|---|---|---|
| 1920×1080 | Low | 0.125 | 0.174 |
| 1920×1080 | Medium | 0.144 | 0.212 |
| 1920×1080 | High | 0.211 | 0.245 |
| 1920×1080 | Ultra | 0.847 | 0.919 |
| 3840×2160 | Low | 0.702 | 0.747 |
| 3840×2160 | Medium | 0.713 | 0.744 |
| 3840×2160 | High | 1.034 | 1.030 |
| 3840×2160 | Ultra | 3.553 | 3.850 |

GPU memory: 12 bytes more per pixel of the shadows, 64 in all: 33 MB at 1080p and 133 MB at 4K at half resolution.

What it means for the games:

- **The hidden layer costs about a tenth of the shadows at half resolution**: +0.015 ms at 1080p in the bench, up
  to +0.03 to 0.05 ms in the showcase, whose figures the clocks blur. On the minimum tier, by estimate, +0.3 to
  0.6 ms at 1080p at Low: kept in every preset ([ADR 0054](decisions/0054-shadows-of-hidden-casters.md)).
- **It grows with the sprites on screen**, which it draws all again, not with the steps or the lights.
- **At full resolution (Ultra) it costs seven to ten times as much** (+0.1 to 0.15 ms at 1080p, +0.3 ms at 4K): why
  the layer is peeled at the shadows' resolution rather than the screen's.

### Shadow meshes ([#126](https://github.com/PolyFacto/Fresnel/issues/126), December 2026)

Same machine and builds as [#83](#shadow-pass-83-december-2026). The shadow maps of
[ADR 0061](decisions/0061-shadow-meshes.md): the mini golf demo (`minigolf_kit`, ten pieces of the test kit, 23
sprites, 620 caster triangles), at 1920×1080, High (maps 2,048/512), read from the profiling overlay (one run each,
its averages over the last second), against `main` at #132 with the kit rendered by `main`'s tools. Here the ball's
light casts shadows too: the dusk sun and the ball hold a channel each, where `main` gave one to the sun only.

| | `render.shadows` before | after | `render.shadow_maps` | GPU frame before | after |
|---|---|---|---|---|---|
| The ball still: no map drawn after the first frame | 0.080 | 0.086 | none | 0.381 | 0.388 |
| The ball rolling: its six faces drawn each frame | 0.080 | 0.087 | 0.009 | 0.381 | 0.398 |

GPU memory: 16 MB for the sun's map and 25 MB for the point lights' faces at High (4 to 64 MB and 6 to 25 MB from
Low to Ultra, [rendering.md](architecture/rendering.md#shadows)), allocated once a mesh casts.

What it means for the games:

- **The shadows of a still level cost one read of a map per pixel and channel**: +0.006 ms here, the maps drawn
  once. A light moving among the casters adds its six faces: 0.009 ms for 620 triangles, six draw calls.
- **The cost of drawing grows with the casters' triangles times the moving lights**, not with the screen: why the
  tool warns above 2,000 triangles a model.
- On the minimum tier, by estimate (ten to twenty times slower), 0.1 to 0.3 ms at 1080p with one moving light: within
  the shadows' budget. To measure on the reference GPU (#105).

### Showing through ([#164](https://github.com/PolyFacto/Fresnel/issues/164), December 2026)

Same machine (Intel Core i9-9900K, NVIDIA GeForce RTX 4070 Ti through Vulkan, Windows 11). The mini golf hole demo
(`examples/minigolf_hole`), its ball resting behind the tree, at 1920×1080, High, read from the profiling overlay
(one run each, its averages over the last second).

| | `render.silhouettes.mask` | `render.silhouettes` |
|---|---|---|
| Silhouettes over the whole screen (rejected) | 0.002 | 0.109 |
| Within a scissor around the ball (kept) | 0.002 | 0.004 |

GPU memory: the mask, 4 bytes a pixel (8 MB at 1080p, 33 MB at 4K), made the first frame something shows through.
CPU: the sprites' colors gathered with the sprites, 4 bytes each, copied in draw order only while an entity shows
through.

What it means for the games:

- **Showing the ball through what hides it costs nothing measurable**: 0.006 ms at 1080p, and nothing at all in a
  frame where nothing shows through.
- **The outline's search must stay around what shows through**: over the whole screen it cost as much as the temporal
  anti-aliasing, for a few pixels of silhouette ([ADR 0076](decisions/0076-silhouettes-of-what-shows-through.md)).
- **The mask grows with the sprites on screen**, whose quads it draws all again (the others collapsed to a point),
  and the silhouettes with the screen area of what shows through: a character filling the screen would cost as much as
  the whole screen did.

### Spot lights ([#182](https://github.com/PolyFacto/Fresnel/issues/182), December 2026)

Same machine (Intel Core i9-9900K, NVIDIA GeForce RTX 4070 Ti through Vulkan, driver 616.92, Windows 11, rustc
1.100.1, release profile with `profiling` and `dev`). The light stress demo at 1280×720, `cargo run -p
fresnel_platform --example light_stress --release --features profiling,dev -- --measure`, Half bloom and SMAA; with
`--spots`, its sparks are spot lights of a 120° cone aimed down instead of point lights. One run each: `main` before
spots, then the three layouts of the GPU's lights tried (ADR 0079).

Point lights, culled, `render.light_culling` + `render.lighting` (GPU), then `render.lights` (gathering, CPU):

| Lights | Before spots (32 bytes) | One 64-byte record | One 32-byte record, spots' shapes apart | **Three records (kept)** |
|---|---|---|---|---|
| 1,024 | 0.012 + 0.058, 0.037 ms | 0.018 + 0.063, 0.063 ms | 0.013 + 0.057, 0.036 ms | **0.012 + 0.057, 0.044 ms** |
| 4,096 | 0.030 + 0.193, 0.151 ms | 0.052 + 0.216, 0.229 ms | 0.033 + 0.190, 0.146 ms | **0.029 + 0.190, 0.165 ms** |
| 16,384 | 0.113 + 0.750, 0.582 ms | 0.189 + 0.819, 1.005 ms | 0.125 + 0.729, 0.565 ms | **0.102 + 0.728, 0.604 ms** |
| 65,536 | 0.453 + 1.698, 2.713 ms | 0.749 + 1.960, 4.693 ms | 0.499 + 1.666, 2.481 ms | **0.413 + 1.705, 2.711 ms** |

Without culling, `render.lighting` at 4,096 point lights: 5.18 ms before spots, 6.45 ms with 64-byte records, 5.28 ms
with three records. The "64-byte" column also sorted whole entries; the next two sort small keys, which brought the
gathering back to its earlier cost (0.24 ms at 4,096 lights with whole entries sorted).

Spot lights in the kept layout, against point lights of the same range:

| Lights | Culling + lighting | Unculled lighting | Most lights in a tile | Gathering, CPU |
|---|---|---|---|---|
| 1,024 | 0.012 + 0.056 ms | 1.199 ms (points 1.190) | 66 (points 82) | 0.095 ms (points 0.044) |
| 4,096 | 0.029 + 0.185 ms | 5.295 ms (points 5.280) | 261 (points 333) | 0.297 ms (points 0.165) |
| 16,384 | 0.103 + 0.724 ms | — | 1,020 (points 1,292) | 1.120 ms (points 0.604) |

What it means for the games:

- **Point lights cost what they did before spots**, on the GPU and the CPU: the three records keep the culling
  reading 16 bytes a light, and the lighting 32, as before.
- **The culling must not branch to find a light's sphere**: one 32-byte record pointing to a spot's shape cost the
  culling 10 to 25 % more, though it read fewer bytes. Spheres computed on the CPU and read alone are the fastest.
- **A spot costs a point light on the GPU**: the cone's mask is a dot product and a smoothstep, lost in the rest of
  the lighting. A cone lights fewer tiles than a point light's sphere (a fifth fewer at 120°, far fewer narrower), so
  spots tend to cost less on screen.
- **A spot costs twice a point light to gather on the CPU** (its aim, cone and bounding sphere each frame): 0.3 ms
  for 4,096 spots on one core, beyond what a game lights with spots.

### Spot and area light shadows ([#184](https://github.com/PolyFacto/Fresnel/issues/184), December 2026)

Same machine as for spot lights. The light test demo (`light_test`, about 100 sprites, the wall, pillar, pedestal,
barrel and brazier casting through their meshes) at 1280×720, High (maps 2,048/512), the light alone, read from the
profiling overlay (one run each, its averages over the last second). A temporary change, not kept, turned the light
by a ten-thousandth of a radian each frame, so that its maps were drawn each frame; then the spot forced through a
cube and the panel's faces never left blank, to compare.

| | `render.shadow_maps` | Draw calls | GPU frame |
|---|---|---|---|
| Spot, one frustum (kept) | 0.017 ms | 25 | 0.310 ms |
| Spot, a cube | 0.032 ms | 30 | 0.375 ms |
| Area light, slanted both ways: no face blank | 0.032 ms | 30 | 0.429 ms |

What it means for the games:

- **A turning or moving spot draws one map, not six**: about half the cost here, where each map's fixed cost
  outweighs a few hundred triangles; near a sixth with many casters, the triangles drawn once instead of six times.
- **A still spot or panel costs what a point light does**: one read of a map per pixel, nothing drawn after its
  first frame.
- **A panel's blank faces save a sixth to a third of its drawing** only when it faces along the world's axes (a
  ceiling panel facing down, a window in a wall along an axis); slanted both ways, as the test's, it draws a point
  light's six faces.

### Area lights ([#183](https://github.com/PolyFacto/Fresnel/issues/183), December 2026)

Same machine and demo as for spot lights; with `--areas`, its sparks are area lights of the same lumens and range,
squares of 30 cm lit underneath. Point lights measured on `main` before area lights and on this branch, two runs each,
alternated (their means here); area lights once.

Point lights, `render.light_culling` + `render.lighting` (GPU), culled, then the lighting unculled:

| Lights | Before area lights | Area lights' code in the one shader | **Two entry points (kept)** |
|---|---|---|---|
| 1,024 | 0.012 + 0.057 ms; 1.195 ms | 0.012 + 0.069 ms; 1.473 ms | **0.012 + 0.056 ms; 1.143 ms** |
| 4,096 | 0.029 + 0.190 ms; 5.25 ms | 0.030 + 0.236 ms; 7.43 ms | **0.030 + 0.188 ms; 5.30 ms** |
| 16,384 | 0.102 + 0.728 ms | 0.104 + 0.914 ms | **0.104 + 0.718 ms** |
| 65,536 | 0.439 + 1.687 ms | 0.424 + 2.162 ms | **0.449 + 1.661 ms** |

Area lights (two entry points, frames with area lights), against the point lights of the kept column:

| Lights | Culling + lighting | Unculled lighting | Most lights in a tile | Gathering, CPU |
|---|---|---|---|---|
| 256 | 0.008 + 0.092 ms | 0.674 ms (points 0.296) | 31 (points 25) | 0.019 ms (points 0.009) |
| 1,024 | 0.013 + 0.249 ms | 3.428 ms (points 1.143) | 102 (points 82) | 0.088 ms (points 0.037) |
| 4,096 | 0.034 + 0.987 ms | 14.55 ms (points 5.30) | 431 (points 333) | 0.304 ms (points 0.155) |
| 16,384 | 0.120 + 3.820 ms | — | 1,722 (points 1,292) | 1.080 ms (points 0.583) |

What it means for the games:

- **An area light costs three point lights per pixel it reaches** (unculled, 3.43 against 1.14 ms for 1,024 lights at
  every pixel): two texture reads and two integrals of four or five edges. One lighting the whole screen at 1080p
  costs about 7 µs: the dozen windows and panels a scene is built around cost a tenth of a millisecond.
- **Area lights reach a few more tiles than point lights of the same range** (a quarter more here): their sphere
  grows by half the diagonal; the tiles behind their lit side are left out. Culled, 1,024 small panels cost 0.26 ms
  against 0.07 ms for point lights: area lights are for what a scene is built around, not for sparks.
- **Point lights cost what they did, in frames without area lights.** With the area lights' code in the one shader,
  never run, point lights lit 15 to 40 % slower: the GPU keeps fewer pixels in flight for the registers that code
  needs. The lighting therefore has two entry points, compiled apart, and takes the one for frames without area
  lights when none is in view. **A frame with an area light in view lights all its lights through the other**: its
  point lights pay those 15 to 40 %, a few hundredths of a millisecond for a scene's few dozen lights.
- **The culling reads an area light's shape only for area lights** (its sphere's radius negative): point lights' culling
  costs what it did.
- **Gathering an area light costs twice a point light on the CPU** (its sides and bounding sphere each frame), as a
  spot does.

### Post-processing ([#188](https://github.com/PolyFacto/Fresnel/issues/188), December 2026)

Same machine and demo as for the quality presets (showcase, `--measure`, every preset over one lap of the round, VSync
off), Windows 11, 2026-12-13, at 1920×1080 and 3840×2160: `main` just before (6ea6320); this branch with its global
volume naming only the exposure (the grading runs, neutral: the shader has no branch for it, only the grain is skipped
at 0); and this branch with every effect on (5,000 K, tint 20, lift 0.02, gamma 1.1, gain 0.9, saturation 1.1,
vignette 0.3, grain 0.05), a temporary change not kept. `render.output` and the GPU frame, in milliseconds; the edge
anti-aliasing (`render.anti_aliasing`, FXAA at Low, SMAA at Medium), which adds the grain there, in the last columns.

| Resolution | Preset | `render.output`, `main` | Neutral grading | Every effect | GPU frame, `main` → every effect | Anti-aliasing, `main` → every effect |
|---|---|---|---|---|---|---|
| 1920×1080 | Low | 0.042 | 0.066 | 0.065 | 0.689 → 0.716 | 0.068 → 0.060 |
| 1920×1080 | Medium | 0.040 | 0.056 | 0.053 | 0.772 → 0.798 | 0.094 → 0.110 |
| 1920×1080 | High | 0.039 | 0.064 | 0.067 | 0.856 → 0.894 | |
| 1920×1080 | Ultra | 0.036 | 0.053 | 0.060 | 1.361 → 1.365 | |
| 3840×2160 | Low | 0.150 | 0.221 | 0.243 | 2.451 → 2.665 | 0.208 → 0.200 |
| 3840×2160 | Medium | 0.149 | 0.204 | 0.216 | 2.641 → 2.904 | 0.293 → 0.313 |
| 3840×2160 | High | 0.141 | 0.214 | 0.257 | 2.965 → 3.506 | |
| 3840×2160 | Ultra | 0.135 | 0.206 | 0.216 | 4.920 → 5.219 | |

The other passes, which did not change, move by up to 30 % between runs, as noted for the presets: the GPU frame's
differences are mostly theirs.

What it means for the games:

- **Grading costs about 0.02 ms at 1080p and 0.07 ms at 4K** on this GPU, whatever the values: half again the
  output's cost, three sRGB conversions and a power per channel and pixel. The grain adds about 0.01 ms at 1080p and
  0.02 ms at 4K, and nothing measurable to FXAA and SMAA.
- **Every preset keeps every effect.** The GPUs of [ADR 0011](decisions/0011-hardware-targets.md), about a twentieth
  of this one, would pay around 0.5 ms more at 1080p at Low, over the 11 ms or so estimated there: the Low preset
  keeps its 60 FPS, to confirm on the hardware ([issue #105](https://github.com/PolyFacto/Fresnel/issues/105)).
- Blending the volumes' looks on the CPU (`render.post_process`) costs what weighing them does
  ([Volumes](#volumes)): microseconds.

### Height fog ([#197](https://github.com/PolyFacto/Fresnel/issues/197), December 2026)

Same machine and demo as for the quality presets (showcase, `--measure`, every preset over one lap of the round,
VSync off), Windows 11, 2026-12-13. A temporary change, not kept, spawned fog volumes: boxes of 1 km around the nave,
turned, with a margin, each naming every field, so that every pixel blends each of them, the worst case. With none,
the lighting skips the fog. `render.lighting` and the GPU frame, in milliseconds, one run each:

| Resolution | Preset | No fog volume | 1 fog volume | 16 fog volumes | GPU frame, none → 16 |
|---|---|---|---|---|---|
| 1920×1080 | Low | 0.101 | 0.087 | 0.230 | 0.710 → 0.710 |
| 1920×1080 | Medium | 0.093 | 0.088 | 0.257 | 0.804 → 0.762 |
| 1920×1080 | High | 0.114 | 0.106 | 0.266 | 0.877 → 0.922 |
| 1920×1080 | Ultra | 0.096 | 0.101 | 0.262 | 1.366 → 1.574 |
| 3840×2160 | Low | 0.417 | 0.436 | 1.006 | 2.520 → 2.985 |
| 3840×2160 | Medium | 0.418 | 0.463 | 1.039 | 2.737 → 3.224 |
| 3840×2160 | High | 0.381 | 0.456 | 1.014 | 3.107 → 3.626 |
| 3840×2160 | Ultra | 0.385 | 0.396 | 0.823 | 4.940 → 5.334 |

The other passes move by up to 30 % between runs, as noted for the presets; at 1080p, the one volume's lighting is
within that noise.

What it means for the games:

- **A scene without fog pays nothing**: the lighting checks one count and goes on.
- **One fog volume costs the lighting about a tenth more at 4K** (0.04 ms), nothing measurable at 1080p: the blend,
  one exponential and the mist's color per pixel.
- **Each fog volume in view costs every pixel** (its shape's distance and its weight), wherever the volume stands:
  16 cost 0.15 ms at 1080p and 0.6 ms at 4K, about 10 µs and 40 µs each. A place's few volumes (a global haze, a
  pit, a crypt) cost hundredths of a millisecond; 32, the most the frame takes, about 0.3 ms at 1080p.
- **Low keeps its target**: on the GPUs of [ADR 0011](decisions/0011-hardware-targets.md), about a twentieth of this
  one, a scene's few fog volumes would cost around 0.5 ms at 1080p, 16 around 3 ms, over the 11 ms or so estimated
  there: within 60 FPS, to confirm on the hardware ([issue #105](https://github.com/PolyFacto/Fresnel/issues/105)).
- Gathering the fog volumes on the CPU (`render.fog`) is a query and a sort of a few dozen entries, as weighing the
  volumes ([Volumes](#volumes)): not measured apart.

### Volumetric fog ([#198](https://github.com/PolyFacto/Fresnel/issues/198), December 2026)

Same machine and demo as for the quality presets (showcase, `--measure`, every preset over one lap of the round,
VSync off), Windows 11, 2026-12-14. A global fog volume filled the nave with haze (density 0.12 at the floor,
falloff 2.5 m): every cell of the grid holds mist, the four braziers and the orbs light it (about 8 point lights in
view), the moon too. Without it, the frame has no fog and the grid does not run. One run each, in milliseconds:
`render.volumetric_fog` lights the cells; `render.light_culling` lists the columns' lights besides the tiles'.

| Resolution | Preset | Grid | `render.light_culling`, no fog → fog | `render.volumetric_fog` | `render.lighting`, no fog → fog | GPU frame, no fog → fog |
|---|---|---|---|---|---|---|
| 1920×1080 | Low | Closed form | 0.015 → 0.015 | — | 0.076 → 0.085 | 0.483 → 0.508 |
| 1920×1080 | Medium | 80 × 45 × 32 | 0.015 → 0.041 | 0.027 | 0.086 → 0.155 | 0.671 → 0.751 |
| 1920×1080 | High | 160 × 90 × 64 | 0.018 → 0.128 | 0.172 | 0.105 → 0.119 | 0.739 → 1.050 |
| 1920×1080 | Ultra | 160 × 90 × 64 | 0.018 → 0.097 | 0.198 | 0.114 → 0.126 | 1.311 → 1.666 |
| 3840×2160 | Low | Closed form | 0.081 → 0.084 | — | 0.432 → 0.456 | 2.387 → 2.426 |
| 3840×2160 | Medium | 80 × 45 × 32 | 0.068 → 0.125 | 0.037 | 0.393 → 0.481 | 2.629 → 2.780 |
| 3840×2160 | High | 160 × 90 × 64 | 0.088 → 0.199 | 0.182 | 0.394 → 0.481 | 3.076 → 3.374 |
| 3840×2160 | Ultra | 160 × 90 × 64 | 0.069 → 0.198 | 0.178 | 0.408 → 0.453 | 5.714 → 5.937 |

The other passes move by up to 30 % between runs, as noted for the presets (Medium's lighting at 1080p among them).
`--fog` now lays mist on the floor instead (density 1.5, falloff 0.2 m), for the demo: measured again, the grid's
passes take the same within 0.02 ms (a cell costs the same whatever its mist), the others moving with the GPU's
clocks.
A first version, each invocation of a column's culling reading the frame's depths with atomics, took 0.16 ms more
at High: one invocation reads them now, for its workgroup.
The shadows were then looked up at four points of each cell instead of one, so that a shadow's edge in the mist
fades instead of stepping (`SHADOW_TAPS`, [rendering](architecture/rendering.md#volumetric-fog)): with the floor's
mist at 1080p, `render.volumetric_fog` went from 0.03 to 0.07 ms at Medium and from 0.24 to 0.36 ms at High, the GPU
frame from 1.22 to 1.42 ms at High (the other passes moving with the clocks too).
The mist just before each surface was then lit as the pixel, from the light its lights bring it: `render.lighting`
took the same, 0.134 ms at High at 1080p against 0.135, and no longer reads the cells.

GPU memory, the same at every resolution (the cells' count is fixed; they grow with the screen): three textures of
8 bytes a cell and the columns' lists, made the first frame a fog volume is in view (a fourth texture, a column and
a row more since #224: [below](#volumetric-fogs-steadiness-224-december-2026)).

| Preset | Cells | Columns' lists | Total |
|---|---|---|---|
| Low | — | — | 0 |
| Medium | 2.8 MB | 1.9 MB (128 lights a column) | 4.6 MB |
| High | 22.1 MB | 14.8 MB (256) | 37 MB |
| Ultra | 22.1 MB | 29.5 MB (512) | 52 MB |

What it means for the games:

- **Medium's grid is nearly free**: about 0.1 ms of GPU at 1080p, 0.2 ms at 4K, and 5 MB.
- **High's costs about 0.4 ms**, at any resolution: the grid is eight times Medium's. Most of it is the
  lighting of the cells, four shadow lookups a cell for each light casting shadows; about a quarter the light culling
  of its 14,400 columns, a workgroup each, though each finds only a few lights: what to make cheaper first if a game
  needs it (smaller workgroups for the columns, then fewer lookups).
- **The cost follows the cells, not the pixels**: the grid's passes take as long at 4K as at 1080p; the lighting
  pass reads the grid for a few hundredths of a millisecond at 1080p, under 0.1 ms at 4K. More lights cost each cell as they cost each pixel; the
  shadow maps' lookups are a cell's largest cost.
- **Low keeps its target**: it runs the closed form of the height fog ([above](#height-fog-197-december-2026)), as
  before; the minimum tier, about a twentieth of this GPU, would pay Medium's grid around 1.5 ms at 1080p, to confirm
  on the hardware ([issue #105](https://github.com/PolyFacto/Fresnel/issues/105)).

### Volumetric fog's steadiness ([#224](https://github.com/PolyFacto/Fresnel/issues/224), December 2026)

A spot's cone in the mist shimmered along its edge as the camera moved, in steps a cell wide. The grid is now
anchored to the world, every light is read at four points of a cell that move through it from frame to frame, and
the history is kept within what the cells around find, in a second dispatch
([rendering](architecture/rendering.md#volumetric-fog),
[ADR 0080](decisions/0080-volumes-and-post-processing.md#amendment-2026-12-14-issue-224)).

**Steadiness**, same machine, 2026-12-14: the light test's view 22 (the spot light alone in both fog volumes), High,
TAA, 1280 × 720, 32 frames captured 7 frames apart, the camera still or panning a pixel between two captures; the
whole picture, then the 160 × 270 pixels holding the cone's edge from the light down to the floor
(`cargo run -p fresnel_platform --example light_test --release --features dev,profiling -- --capture-run=22
[--pan-px=1]`, then `cargo run -p fresnel_tools --release -- steadiness target/light_test/run [--pan-px 1]
[--region 170,250,160,270]`; [how it works](architecture/rendering.md#steadiness)). Luma in levels of 255.

| The cone's edge | Pixels varying by 4 levels or more | By 8 or more | By 16 or more | By 32 or more | 99th percentile of the deviation | Least steady pixel's deviation |
|---|---|---|---|---|---|---|
| Still, before | 1.00 % | 0.63 % | 0.35 % | 0.18 % | 1.07 | 33.6 |
| Still, after | 1.39 % | 0.84 % | 0.23 % | 0.00 % | 1.57 | 6.6 |
| Panning, before | 3.05 % | 1.79 % | 1.16 % | 0.67 % | 5.44 | 28.5 |
| Panning, after | 1.52 % | 0.87 % | 0.28 % | 0.00 % | 1.65 | 6.6 |

| The whole picture | Pixels varying by 4 levels or more | By 16 or more | By 32 or more | Least steady pixel's deviation |
|---|---|---|---|---|
| Still, before → after | 0.18 % → 0.20 % | 0.03 % → 0.02 % | 0.01 % → 0.00 % | 33.6 → 16.8 |
| Panning, before → after | 0.79 % → 0.72 % | 0.13 % → 0.08 % | 0.05 % → 0.01 % | 28.5 → 26.2 |

- **Panning, the edge no longer steps**: the pixels varying by 16 levels or more, what anyone sees, fall to a
  quarter, and none varies by 32 any more. The picture pans as steadily as it stands: the two "after" rows are the
  same.
- **What is left is the air next to the lamp**, a cell or two around it, still or panning: its light changes the
  most across a cell there, and the points it is read at move. It varies less than before at its worst (6.6 levels
  of deviation against 33.6), over a few more pixels by 4 to 8 levels when the camera stands still. Blending a
  twentieth of each frame instead of a tenth (`CURRENT_SHARE`) brings the still camera to 1.07 %, 0.45 % and 0.00 %
  by 4, 8 and 16 levels, the panning one to 1.21 %, 0.48 % and 0.02 %: not done, the mist would follow a
  flickering or moving light twice as slowly; to judge on a game's scene if the lamp's own air shows.
- **The picture is the same** but along the cone's edge and at its tip, which the cells cut short before: 0.15
  level apart on average between the means of both runs, the 99th percentile at 1.5.

**Cost**, the showcase's series as for [the volumetric fog](#volumetric-fog-198-december-2026) (`--measure --fog`,
1920×1080, mist on the floor, about 8 point lights in view), two series before and two after, in milliseconds:

| Preset | Grid | `render.volumetric_fog`, before → after | `render.light_culling` | GPU frame |
|---|---|---|---|---|
| Medium | 81 × 46 × 32 | 0.093 and 0.098 → 0.108 and 0.120 | 0.036 and 0.036 → 0.048 and 0.054 | 1.215 and 1.219 → 1.316 and 1.341 |
| High | 161 × 91 × 64 | 0.577 and 0.578 → 0.730 and 0.740 | 0.118 and 0.118 → 0.143 and 0.148 | 1.705 and 1.708 → 1.935 and 1.978 |
| Ultra | 161 × 91 × 64 | 0.453 and 0.447 → 0.617 and 0.610 | 0.122 and 0.130 → 0.144 and 0.142 | 2.413 and 2.386 → 2.709 and 2.739 |

- **High's grid costs about 0.2 ms more**, 0.15 ms of it in its own pass: the second dispatch, a workgroup per
  column again, reading each cell and the four next to it (0.05 ms; the eight around cost 0.12 ms and steadied
  nothing more), and every light's distance and cone found at four points of a cell instead of one. The shadow
  maps' lookups, four a cell already, are the same.
- **Medium's frame takes about 0.1 ms more**, of which its fog pass 0.02 ms and the light culling 0.015 ms; the
  rest shows on `render.lighting` (0.225 → 0.31 to 0.33 ms in every series), whose shader only gained the grid's
  offset. A series with one point a cell in the fog pass, the lighting's shader the same, gave 0.217 ms again: the
  GPU's clocks, as noted for the presets, not the lighting's work. To measure again on the minimum tier
  ([issue #105](https://github.com/PolyFacto/Fresnel/issues/105)).
- **Memory**: a fourth texture of cells (the frame's, before blending) and a column and a row more:

| Preset | Cells | Columns' lists | Total |
|---|---|---|---|
| Medium | 3.8 MB | 1.9 MB (128 lights a column) | 5.7 MB |
| High | 30.0 MB | 15.1 MB (256) | 45 MB |
| Ultra | 30.0 MB | 30.1 MB (512) | 60 MB |

### Fog noise ([#220](https://github.com/PolyFacto/Fresnel/issues/220), December 2026)

Same machine and demo as for the quality presets (showcase, `--measure`, every preset over one lap of the round,
VSync off), Windows 11, 2026-12-14. `--fog` lays its mist on the nave's floor (density 1.5, falloff 0.2 m), now broken
up by noise (its height ± 15 cm, its density ± 90 %, swirls of 1.5 m); a temporary build, not kept, left it even. One
run each, in milliseconds:

| Resolution | Preset | `render.lighting`, even → noise | `render.volumetric_fog`, even → noise | GPU frame, even → noise |
|---|---|---|---|---|
| 1920×1080 | Low | 0.088 → 0.117 | — | 0.533 → 0.624 |
| 1920×1080 | Medium | 0.130 → 0.172 | 0.093 → 0.077 | 0.774 → 0.892 |
| 1920×1080 | High | 0.126 → 0.214 | 0.279 → 0.424 | 1.153 → 1.392 |
| 1920×1080 | Ultra | 0.137 → 0.191 | 0.344 → 0.500 | 1.830 → 2.002 |
| 3840×2160 | Low | 0.486 → 0.598 | — | 2.669 → 2.585 |
| 3840×2160 | Medium | 0.533 → 0.836 | 0.057 → 0.071 | 3.227 → 3.167 |
| 3840×2160 | High | 0.523 → 0.784 | 0.326 → 0.452 | 3.909 → 3.901 |
| 3840×2160 | Ultra | 0.554 → 0.776 | 0.353 → 0.436 | 6.813 → 6.565 |

The other passes move by up to 30 % between runs, as noted for the presets: the G-buffer's alone moved by 0.15 ms
between the two runs at 4K, so the GPU frame says little; the lighting's and the grid's own times are what the noise
changes. Medium's grid, under 0.1 ms, is within that noise.

The noise was first computed in the shader (Perlin's noise, hashing the lattice's corners for each octave): at 1080p,
`render.lighting` took 0.354 ms at Low, 0.474 at Medium, 0.579 at High and 0.547 at Ultra, and
`render.volumetric_fog` 0.068, 0.358 and 0.425 from Medium up. Read from a 64³ texture instead, each octave one
filtered lookup, the lighting pays nine times less at Low; the grid pays more (0.15 ms against 0.06 at High), but only
from Medium up, and one noise must serve both kinds of fog ([ADR 0082](decisions/0082-fog-noise.md)). Turning the
octaves by one sine and cosine per noise instead of one per octave moved the times within the runs' spread.

What it means for the games:

- **A mist without noise pays nothing more**: one test per fogged point.
- **At Low, the noise costs the lighting about 0.03 ms at 1080p and 0.1 ms at 4K**: eight filtered lookups per pixel,
  four for the height and four for the density. The GPUs of [ADR 0011](decisions/0011-hardware-targets.md), about a
  twentieth of this one, would pay around 0.6 ms at 1080p, over the 11 ms or so estimated there: **Low keeps its
  target**, to confirm on the hardware ([issue #105](https://github.com/PolyFacto/Fresnel/issues/105)).
- **From Medium up, about 0.05 to 0.1 ms in the lighting at 1080p** (it reads the fog twice, above the grid and at
  the surface), **0.2 to 0.3 ms at 4K**, and **0.15 ms in High's and Ultra's grid** at any resolution: its 920,000
  cells read eight lookups each. A noisy mist costs High about 0.25 ms at 1080p.
- **256 KB of GPU memory and 10 ms of CPU at startup** (a release build), whether a scene has fog or not.

### Decals ([#102](https://github.com/PolyFacto/Fresnel/issues/102), December 2026)

Same machine and demo as for the quality presets (showcase, `--measure`, every preset over one lap of the round,
VSync off), Windows 11, 2026-12-13. `--decals` covers the nave's floor with 256 scorch marks, as many as the
default `DecalLimit`: a grid of 8 across and 32 along, each mark about 2 m wide, 1.75 m from the next across and
1 m along. Every pixel of the floor lies under two or three boxes: the worst case of a battle's aftermath. One run
each, in milliseconds:

| Resolution | Preset | `render.decals` | GPU frame, none → 256 |
|---|---|---|---|
| 1920×1080 | Low | 0.110 | 0.648 → 0.827 |
| 1920×1080 | Medium | 0.143 | 0.722 → 1.007 |
| 1920×1080 | High | 0.148 | 0.804 → 1.065 |
| 1920×1080 | Ultra | 0.147 | 1.253 → 1.536 |
| 3840×2160 | Low | 0.504 | 2.494 → 2.872 |
| 3840×2160 | Medium | 0.583 | 2.690 → 3.344 |
| 3840×2160 | High | 0.594 | 3.070 → 3.658 |
| 3840×2160 | Ultra | 0.593 | 4.209 → 5.448 |

`render.decals` holds the copy of the normals (from Medium) and the pass. Without decals the zone is empty and the
frame pays nothing. The other passes move by up to 30 % between runs, as noted for the presets: the frame grew a
little more than the pass did, and the 4K Ultra run without decals was a slow one (7 ms on the CPU).

GPU memory: the stencil, 1 byte a pixel in the G-buffer's depth (2 MB at 1080p, 8 MB at 4K, or up to 4 bytes where
the driver pads it); from Medium, the copy of the normals, 8 bytes a pixel (17 MB at 1080p, 66 MB at 4K), made the
first frame a decal is drawn. CPU: 80 bytes of instance a decal; gathering and sorting them is a query and a sort,
not measured apart.

What it means for the games:

- **A floor covered with 256 marks costs about 0.15 ms at 1080p, 0.6 ms at 4K**: each pixel inside a box reads the
  depth, tests the stencil, rebuilds its position and samples four layers. The cost follows the screen area the
  boxes cover, not their count: a few marks here and there cost hundredths of a millisecond.
- **The relief costs a quarter more**: the copy of the normals and the normals' blend, 0.03 ms at 1080p and 0.08 ms
  at 4K. Low saves that.
- **Boxes deeper than needed cost more**: a box is drawn wherever it covers the screen, and a pixel is rejected only
  once its depth is read. A mark laid flat on a flat floor gains nothing from a 1 m depth; the default suits uneven
  ground, and games may lower `depth_m` for marks laid by the hundred.
- **Low keeps its target**: on the GPUs of [ADR 0011](decisions/0011-hardware-targets.md), about a twentieth of
  this one, the same floor would cost around 2 ms at 1080p, over the 11 ms or so estimated there: within 60 FPS, to
  confirm on the hardware ([issue #105](https://github.com/PolyFacto/Fresnel/issues/105)).

### M8 together ([#190](https://github.com/PolyFacto/Fresnel/issues/190), December 2026)

Same machine and demo as for the quality presets (showcase, `--measure`, every preset over one lap of the round, VSync
off), Windows 11, 2026-12-14. Everything M8 added, at once: `--lights` hangs a lamp (a spot light of 6,000 lm, a cone
of 40°) over each of the three metal balls and sets four panels of cold light (area lights of 1.2 × 0.6 m, 600 lm)
high on the walls, all casting shadows; `--graded` gives the middle of the nave its own grading, every effect on;
`--fog` lays mist on the whole floor; `--decals` covers it with 256 scorch marks. About 15 lights in view instead of 8.
One run each, in milliseconds: the GPU frame without them, with all of them but the decals, with all of them; and the
passes that changed, with all of them.

| Resolution | Preset | GPU frame: none → M8 but decals → M8 | `render.lighting` | `render.light_culling` | `render.volumetric_fog` | `render.decals` | `render.shadows` |
|---|---|---|---|---|---|---|---|
| 1920×1080 | Low | 0.724 → 0.925 → 1.053 | 0.116 → 0.285 | 0.021 → 0.018 | — | 0.117 | 0.199 → 0.221 |
| 1920×1080 | Medium | 0.839 → 1.324 → 1.479 | 0.119 → 0.407 | 0.018 → 0.050 | 0.105 | 0.201 | 0.221 → 0.172 |
| 1920×1080 | High | 0.937 → 1.743 → 1.901 | 0.104 → 0.343 | 0.018 → 0.130 | 0.494 | 0.143 | 0.267 → 0.262 |
| 1920×1080 | Ultra | 1.552 → 2.186 → 2.390 | 0.100 → 0.314 | 0.016 → 0.107 | 0.421 | 0.174 | 0.943 → 0.836 |
| 3840×2160 | Low | 2.547 → — → 3.384 | 0.413 → 0.921 | 0.123 → 0.108 | — | 0.484 | 0.795 → 0.605 |
| 3840×2160 | Medium | 2.770 → — → 4.343 | 0.377 → 1.262 | 0.115 → 0.100 | 0.071 | 0.607 | 0.850 → 0.606 |
| 3840×2160 | High | 3.134 → — → 4.934 | 0.391 → 1.286 | 0.097 → 0.154 | 0.367 | 0.599 | 0.981 → 0.672 |
| 3840×2160 | Ultra | 5.825 → — → 7.037 | 0.403 → 1.214 | 0.098 → 0.158 | 0.372 | 0.599 | 3.780 → 3.007 |

The shadows took less with M8's lights in some rows: the lamps and panels, brighter where the camera looks, took
channels from the fires, whose cubes cost more than a spot's frustum. The other passes move by up to 30 % between
runs, as noted for the presets.

What it means for the games:

- **Everything M8 added costs this GPU 0.3 ms at 1080p at Low, 1 ms at High, 1.8 ms at 4K at High**, in a place
  stacking them all: half of it the lighting of the new lights (an area light costs about three point lights where
  it reaches), at High the volumetric fog's grid (0.5 ms), then the decals over the whole floor. The grading adds
  nothing measurable ([Post-processing](#post-processing-188-december-2026)).
- **The minimum tier would miss 60 FPS here, by this estimate**: about a twentieth of this GPU
  ([ADR 0011](decisions/0011-hardware-targets.md)), it would take around 18 ms at 1080p at Low for this place
  without the decals, 21 ms with them, against 16.7 ms; the nave without M8's additions around 14 ms. The estimate
  is rough (it scales every pass by compute alone), and no such hardware has measured it yet
  ([issue #105](https://github.com/PolyFacto/Fresnel/issues/105)), but a place lit by many shadowed area lights,
  misty everywhere and covered with marks, is what a game must keep for its showpieces, not every room. Most of the
  Low frame's growth is the area lights' lighting: what to cut first at Low if the hardware confirms it.

### Shadows by place ([#223](https://github.com/PolyFacto/Fresnel/issues/223), December 2026)

Same machine and demo as [M8 together](#m8-together-190-december-2026) (showcase, `--measure`, every preset over one
lap of the round, VSync off), Windows 11, 2026-12-14, with `--lights --graded --fog`: the three lamps (spot lights),
the four panels (area lights) and the fires, every one casting shadows, about 15 lights in view. Every shadowed light
in view now casts its shadows wherever it lights ([ADR 0083](decisions/0083-shadows-by-place.md)), where before
only the four (two at Low, three at Medium) brightest where the camera looked did. `main` and this change measured
one after the other, one run each, in milliseconds: before → after.

| Resolution | Preset | GPU frame | `render.shadows` | `render.lighting` | `render.volumetric_fog` |
|---|---|---|---|---|---|
| 1920×1080 | Low | 0.896 → 1.073 | 0.188 → 0.328 | 0.272 → 0.331 | — |
| 1920×1080 | Medium | 1.297 → 1.372 | 0.332 → 0.333 | 0.315 → 0.415 | 0.081 → 0.122 |
| 1920×1080 | High | 1.791 → 2.078 | 0.202 → 0.410 | 0.342 → 0.374 | 0.562 → 0.650 |
| 1920×1080 | Ultra | 2.229 → 2.978 | 0.913 → 1.436 | 0.311 → 0.383 | 0.410 → 0.541 |
| 3840×2160 | Low | 2.975 → 3.713 | 0.760 → 1.148 | 1.026 → 1.153 | — |
| 3840×2160 | Medium | 3.808 → 4.483 | 0.817 → 1.204 | 1.229 → 1.487 | 0.086 → 0.103 |
| 3840×2160 | High | 4.309 → 5.325 | 0.823 → 1.239 | 1.219 → 1.587 | 0.338 → 0.508 |
| 3840×2160 | Ultra | 6.398 → 8.978 | 3.021 → 5.404 | 1.272 → 1.361 | 0.381 → 0.492 |

The shadow pass's steps timed apart (a temporary change, not kept; 1080p, without the fog), before → after, at Low:
the march 0.023 → 0.079, the temporal step 0.039 → 0.063, the blur 0.038 → 0.051; at Ultra the march
0.352 → 0.834, the temporal step 0.164 → 0.269. Of the march's growth at Low, about 0.034 ms is choosing each
place's lights (weighing every slot, reading the previous frame's choice), the rest marching the lights that now
light each place instead of the camera's four. A first version, choosing and matching lights through arrays and
vector components indexed in loops, cost three times as much in the march and the temporal step: the GPU kept those
arrays in memory, not in registers. Comparing whole vectors instead (`slots_of`, `matched_slot`) brought it down to
these figures. The volumetric fog grows because every shadowed light now has its maps, which the mist reads: its
shafts behind every pillar, not only the four channels'.

In the crypt (`minigolf_hole`, 1600×900, High, the profiling overlay's averages at the tee, every brazier lit, one
run each): `render.shadows` 0.139 → 0.204 ms, `render.lighting` 0.234 → 0.274 ms, the volumetric fog unchanged.

What it means for the games:

- **Every shadowed light casting its shadows wherever it lights costs this GPU 0.1 to 0.3 ms at 1080p** in a place
  with fifteen lights, eleven of them casting shadows; 0.75 ms at Ultra, whose shadows are found at full resolution,
  four times the pixels choosing their lights. In the crypt, about 0.1 ms at High.
- **On the minimum tier, by the usual estimate (twenty times this GPU), about 3.5 ms more at Low** in this
  showpiece, 21 ms for the frame against 18 before, where 60 FPS asks 16.7: the nave with all of M8 at once was
  already over. The crypt adds about 2 ms there. Lights given `casts_shadows` are the lever: each costs where it
  lights, not where the camera looks, so a level's fill lights should cast none.
- **Memory**: a shadowed point or area light in view holds 6 MB of maps at High and Ultra, 1.5 MB at Low and Medium;
  the crypt's nine, about 50 MB at High (25 MB before, for four).

### Reflections, prototype ([#192](https://github.com/PolyFacto/Fresnel/issues/192), December 2026)

Same machine and demo as for the quality presets (showcase, `--measure`, every preset over one lap of the round, VSync
off), Windows 11, 2026-12-14, on the prototype's branch `proto/192-reflections` (never merged):
`--reflections=mirror`, `--reflection-scale=2` for rays at half resolution, `--reflection-steps=<n>`, and
`--floor-roughness=0.15` to make the whole floor reflect. Its two passes together (`render.reflections.trace` and
`render.reflections.resolve`), milliseconds a frame, the mean of the four presets' laps:

| Rays | 1080p, whole floor | 1080p, the nave as it is | 4K, whole floor |
|---|---|---|---|
| Full resolution, 32 steps | 0.50 | 0.28 | |
| Half resolution, 32 steps | 0.30 | 0.14 | 1.31 |
| Half resolution, 16 steps | 0.29 | | |

The GPU frame at High without reflections: 0.88 ms at 1080p, 3.72 ms at 4K. Steps hardly count, the resolution
does; the gathering pass, at the screen's resolution, is the larger half at half resolution. What it decided, and the
steadiness measured with it: [ADR 0084](decisions/0084-reflections.md). #193 measures the real passes.

### Screen-space reflections ([#193](https://github.com/PolyFacto/Fresnel/issues/193), December 2026)

Same machine and demo as for the quality presets (showcase, `--measure`, every preset over one lap of the round, VSync
off), Windows 11, 2026-12-14. The nave as it is reflects in its three metal balls and the braziers' bowls alone;
`--wet` covers most of its floor with puddles (60 of the test scene's `puddle`, 2.4 times their size, a
decal flattening the flags' relief), in which the fires, the orbs and the pillars show: the most a level would ask.
One run each, in milliseconds: the rays (`render.reflections.trace`), the gathering
(`render.reflections.gather`), and the GPU frame.

| Resolution | Preset (rays) | The nave: rays, gathering | The nave: GPU frame | Wet floor: rays, gathering | Wet floor: GPU frame |
|---|---|---|---|---|---|
| 1920×1080 | Low (none) | — | 0.722 | — | 1.040 |
| 1920×1080 | Medium (half, 16 steps) | 0.046, 0.073 | 0.972 | 0.065, 0.158 | 1.723 |
| 1920×1080 | High (half, 32 steps) | 0.062, 0.074 | 1.066 | 0.090, 0.185 | 1.981 |
| 1920×1080 | Ultra (full, 32 steps) | 0.248, 0.068 | 2.073 | 0.344, 0.140 | 2.900 |
| 3840×2160 | Low (none) | — | 3.126 | — | 3.296 |
| 3840×2160 | Medium (half, 16 steps) | 0.226, 0.210 | 3.847 | 0.292, 0.477 | 4.650 |
| 3840×2160 | High (half, 32 steps) | 0.290, 0.198 | 4.240 | 0.414, 0.491 | 5.075 |
| 3840×2160 | Ultra (full, 32 steps) | 0.498, 0.187 | 7.801 | 1.055, 0.413 | 8.888 |

The wet floor's frames also pay its 60 decals (0.07 to 0.16 ms at 1080p, 0.5 ms at 4K). Against the prototype
([above](#reflections-prototype-192-december-2026)), both passes together: 0.14 ms then and now in the nave at 1080p
at half resolution; 0.28 ms for 0.30 with a reflecting floor; 0.91 ms for 1.31 at 4K; 0.48 ms for 0.50 at full
resolution. The gathering was trimmed where it reads: it tells a ray of the same surface from the depths alone (no
position rebuilt for each of its thirteen rays), and takes the nearest rays alone where its disk is under half a
pixel of the rays, which is every pixel reflecting nothing far. It stays the larger half at half resolution, since it
runs at the screen's.

Since then the rays walk each step they may have entered something in, a pixel at a time, instead of halving it
(what a ray finds no longer depends on where its steps fall, on a wall or a pedestal). Measured again at 1080p, the
rays' pass alone: 0.10 ms in the nave for 0.06 at Medium and High, 0.32 ms for 0.25 at Ultra; with a wet floor,
0.14 ms for 0.09, and 0.54 ms for 0.34 at Ultra. The table above and the figures below predate it, and #248
replaced that walk: what reflections cost and how steady they are now is
[below](#reflections-rays-that-skip-nothing-248-december-2026).

What it means for the games:

- **Reflections cost this GPU 0.12 to 0.14 ms at 1080p in a place with a few polished things, 0.22 to 0.28 ms with
  most of its floor wet**, at Medium and High; 0.3 to 0.5 ms at Ultra, whose rays are found at every pixel. At 4K,
  0.4 to 0.5 ms, up to 0.9 ms wet; 1.5 ms at Ultra.
- **A place reflecting nothing still pays about 0.1 ms at 1080p and 0.4 ms at 4K**: both passes visit every pixel to
  find out. Low has none, which is the minimum tier's preset ([ADR 0011](decisions/0011-hardware-targets.md)): it
  pays nothing, and its puddles show the lights' highlights and the ambient light alone.
- **Medium takes High's thirty-two steps.** The Medium rows above were measured with sixteen, as the issue asked:
  they saved 0.02 to 0.03 ms at 1080p and 0.1 ms at 4K with a wet floor, and in the light test the ball on its
  pedestal, a meter above the polished slab, showed in it cut and out of place, with specks along the slab's near
  edge. With thirty-two, Medium's reflections are High's, and cost what High's rows say.
- **Memory**: 23 MB at 1080p and 90 MB at 4K at half resolution, 41 MB and 166 MB at full
  ([rendering.md](architecture/rendering.md#reflections)).

**Steadiness**, as [the temporal anti-aliasing's](#temporal-anti-aliasings-steadiness-228-december-2026): the light
test, 1280 × 720, 32 frames, every light under the moon without reflections (view 13) and with them (view 28: the
polished slab, the puddle, the metal ball), the share of the pixels varying by 4, 8 and 16 levels or more.

| Camera | Preset, anti-aliasing | Without reflections | With reflections |
|---|---|---|---|
| Still | High, none | 0.01 %, 0.00 %, 0.00 % | 0.01 %, 0.00 %, 0.00 % |
| Still | High, temporal | 0.14 %, 0.05 %, 0.02 % | 0.24 %, 0.09 %, 0.03 % |
| Still | Ultra, none | | 0.04 %, 0.00 %, 0.00 % |
| Panning a pixel between captures | High, none | 0.19 %, 0.05 %, 0.02 % | 0.70 %, 0.32 %, 0.16 % |
| Panning | High, temporal | 0.97 %, 0.25 %, 0.07 % | 1.32 %, 0.39 %, 0.11 % |
| Panning | Ultra, none | 0.07 %, 0.00 %, 0.00 % | 0.21 %, 0.09 %, 0.04 % |
| Panning | Ultra, temporal | 1.01 %, 0.24 %, 0.06 % | 1.21 %, 0.34 %, 0.09 % |

A still picture does not change: the reflections have no noise and no history. Panning, rays at half resolution
make 0.5 % of the pixels vary by 4 levels or more, 0.14 % at full resolution: a ray stands for 2 × 2 pixels, and as
the camera moves the rays fall on other pixels of the picture, so the edges of what a polished surface mirrors (the
test model's legs, the slab's rim) flip between two rays, as the shadows at half resolution do beside silhouettes
([Shadows' steadiness](#shadows-steadiness-229-december-2026)). The temporal anti-aliasing, High's and Ultra's,
takes most of it into its own shimmer: 0.35 % more with reflections than without. Within what the prototype
measured for rays that are not drawn at random ([ADR 0084](decisions/0084-reflections.md)).

### Reflections: rays that skip nothing ([#248](https://github.com/PolyFacto/Fresnel/issues/248), December 2026)

A flame's reflection in a puddle came out as blocks that changed as the camera moved. The rays now walk through a
pyramid of the nearest depths and read every pixel where they may meet something, 128 depths at most; what casts its
shadows by its mesh is no longer hollow to them
([rendering.md](architecture/rendering.md#reflections), [ADR 0084](decisions/0084-reflections.md#amendment-2026-12-15-issue-248)).

**Cost.** Same machine and demo as for the quality presets (showcase, `--measure`, every preset over one lap of the
round, VSync off), Windows 11, 2026-12-15, one run each, in milliseconds: the depth pyramid
(`render.reflections.depths`), the rays (`render.reflections.trace`), the gathering (`render.reflections.gather`),
and the GPU frame. These replace [#193's table](#screen-space-reflections-193-december-2026).

| Resolution | Preset (rays) | The nave: depths, rays, gathering | The nave: GPU frame | Wet floor: depths, rays, gathering | Wet floor: GPU frame |
|---|---|---|---|---|---|
| 1920×1080 | Low (none) | — | 0.873 | — | 0.982 |
| 1920×1080 | Medium (half, 128 depths) | 0.024, 0.114, 0.062 | 1.214 | 0.036, 0.175, 0.123 | 1.604 |
| 1920×1080 | High (half, 128 depths) | 0.048, 0.114, 0.070 | 1.247 | 0.034, 0.176, 0.121 | 1.643 |
| 1920×1080 | Ultra (full, 128 depths) | 0.036, 0.326, 0.064 | 2.347 | 0.033, 0.653, 0.127 | 2.875 |
| 3840×2160 | Low (none) | — | 2.873 | — | 3.150 |
| 3840×2160 | Medium (half, 128 depths) | 0.097, 0.358, 0.186 | 3.953 | 0.104, 0.744, 0.443 | 5.014 |
| 3840×2160 | High (half, 128 depths) | 0.096, 0.349, 0.177 | 4.214 | 0.121, 0.841, 0.465 | 5.431 |
| 3840×2160 | Ultra (full, 128 depths) | 0.095, 0.701, 0.167 | 7.888 | 0.088, 2.574, 0.408 | 10.500 |

What it means for the games:

- **Finding everything costs 0.04 to 0.07 ms more at 1080p on Medium and High**: the pyramid and the rays together
  take 0.14 to 0.16 ms in a place with a few polished things and 0.21 ms with most of its floor wet, where the rays
  alone took 0.10 and 0.14 ms. On Ultra, 0.36 ms for 0.32 and 0.69 ms for 0.54. The gathering does not change.
- **The pyramid is 0.02 to 0.05 ms at 1080p and 0.1 ms at 4K**, whatever reflects; Low does not make it.
- **4K pays more, since a ray crosses twice the pixels**: with most of the floor wet, the rays take 0.74 to
  0.84 ms on Medium and High where they took 0.29 to 0.41, and 2.6 ms on Ultra for 1.1; in the nave as it is, 0.35 ms
  for 0.29 and 0.70 ms for 0.50. The frame stays at 5.0 to 5.4 ms on Medium and High there. Rays at half
  resolution reading the pyramid no finer than their own pixels would take about half of it back: not tried.
- **The most depths a ray reads matters at the margin**: most rays read a few tens. With 64, the columns of rays
  running beside a character's arm or a pedestal's edge hurried too early and the puddle's rays with them: 0.44 %
  of the light test's picture varying by 4 levels or more on Ultra with the camera panning and 1.16 % of the
  puddle, for 0.20 % and 0.25 % with 128, and 0.14 % of the picture with no limit at all.
- **Memory**: the pyramid adds 3 MB at 1080p and 11 MB at 4K: 26 MB and 101 MB in all at half resolution, 44 MB and
  177 MB at full ([rendering.md](architecture/rendering.md#reflections)).

**Steadiness**, as [the temporal anti-aliasing's](#temporal-anti-aliasings-steadiness-228-december-2026): the light
test's view 28 (every light under the moon, with the reflections), 1280 × 720, 32 frames; the share of the pixels
varying by 4, 8, 16 and 32 levels or more, in the puddle before the brazier (`--region 150,560,160,90`), then in the
whole picture. "Drifting" pans a pixel and a quarter between two captures (`--pan-px=1.25`), which this issue added:
the frames are then moved back between their pixels, every edge of the picture varies a little of its own, and a
drifting row compares with another drifting row only.

| Camera | Preset, anti-aliasing | The puddle, before | The puddle, now | The picture, before | The picture, now |
|---|---|---|---|---|---|
| Still | High, none | 0.00, 0.00, 0.00, 0.00 % | 0.00, 0.00, 0.00, 0.00 % | 0.01, 0.00, 0.00, 0.00 % | 0.01, 0.00, 0.00, 0.00 % |
| Still | High, temporal | 1.62, 0.67, 0.31, 0.04 % | 0.36, 0.09, 0.01, 0.00 % | 0.26, 0.10, 0.03, 0.01 % | 0.28, 0.09, 0.03, 0.01 % |
| Panning a pixel | Medium, SMAA | 4.88, 2.88, 1.69, 0.74 % | 2.81, 1.11, 0.44, 0.14 % | 0.84, 0.38, 0.17, 0.06 % | 0.91, 0.37, 0.16, 0.06 % |
| Panning | High, none | 4.65, 2.73, 1.73, 0.78 % | 2.68, 1.03, 0.46, 0.14 % | 0.72, 0.32, 0.16, 0.07 % | 0.80, 0.31, 0.15, 0.07 % |
| Panning | High, temporal | 6.92, 2.49, 0.91, 0.14 % | 2.90, 0.59, 0.12, 0.01 % | 1.36, 0.40, 0.11, 0.04 % | 1.37, 0.38, 0.11, 0.04 % |
| Panning | Ultra, none | 0.45, 0.19, 0.10, 0.08 % | 0.25, 0.10, 0.04, 0.02 % | 0.18, 0.06, 0.02, 0.01 % | 0.20, 0.05, 0.02, 0.01 % |
| Panning | Ultra, temporal | 4.60, 1.59, 0.51, 0.03 % | 1.94, 0.31, 0.05, 0.00 % | 1.20, 0.32, 0.09, 0.02 % | 1.23, 0.33, 0.08, 0.02 % |
| Drifting | Medium, SMAA | 13.49, 7.99, 4.37, 2.04 % | 8.21, 3.63, 1.49, 0.50 % | 4.33, 2.12, 0.81, 0.24 % | 4.41, 2.11, 0.79, 0.24 % |
| Drifting | High, none | 12.40, 7.39, 4.45, 2.15 % | 7.19, 3.19, 1.74, 0.56 % | 3.81, 1.78, 0.75, 0.28 % | 3.88, 1.78, 0.74, 0.27 % |
| Drifting | High, temporal | 7.15, 2.86, 0.85, 0.10 % | 2.93, 0.95, 0.15, 0.07 % | 1.39, 0.42, 0.14, 0.05 % | 1.41, 0.41, 0.14, 0.06 % |
| Drifting | Ultra, none | 7.02, 4.30, 2.91, 1.29 % | 4.38, 2.23, 1.31, 0.33 % | 3.32, 1.52, 0.60, 0.22 % | 3.38, 1.50, 0.60, 0.21 % |
| Drifting | Ultra, temporal | 4.40, 1.77, 0.36, 0.00 % | 1.73, 0.51, 0.03, 0.00 % | 1.25, 0.36, 0.12, 0.04 % | 1.28, 0.34, 0.11, 0.04 % |

- **The flame's reflection no longer breaks up**: in the puddle, with the camera panning and no temporal
  anti-aliasing, the pixels varying by 32 levels or more (the blocks jumping) go from 0.78 % to 0.14 % on High and
  from 0.74 % to 0.14 % on Medium; by 4 levels or more, from 4.7 % to 2.7 %. Under the temporal anti-aliasing, from
  6.9 % to 2.9 %, and a still picture's shimmer there from 1.6 % to 0.4 %. In the pictures it is one shape, as in
  Cycles, where it was a band with pieces around it that came and went.
- **What is left on Medium and High is the half resolution's**, as measured for #193: a ray stands for 2 × 2 pixels,
  and the rim of what a puddle mirrors flips between two rays as the camera moves. Ultra, a ray a pixel, has 0.25 %.
  Without reflections at all (view 13), the same rectangle varies by 0.16 % panning and 1.96 % drifting: the
  drifting rows' floor.
- **Drifting shows the same gain**: 12.4 % to 7.2 % on High in the puddle, 2.15 % to 0.56 % at 32 levels; under
  the temporal anti-aliasing, 7.2 % to 2.9 %.
- **The whole picture is where it was**: within 0.1 % at every row. Its reflections (the test model's legs and the
  pedestal in the slab, the metal ball) were found before and are found now.
- **No pixel of lag as the camera pans**: at a pixel a frame on Ultra, the slab's reflections of a frame moved back
  match the still camera's best at no offset (mean difference 0.7 level, against 1.9 and 2.2 a pixel either way),
  as the things themselves do. A thing that moves is read through its own motion in the same way; its reflection
  takes its light of the frame before.

### The ambient light by place ([#194](https://github.com/PolyFacto/Fresnel/issues/194), December 2026)

Same machine and demo as for the quality presets (showcase, `--measure`, every preset over one lap of the round, VSync
off), Windows 11, 2026-12-15. A temporary change, not kept, spawned volumes carrying an ambient light: boxes of 1 km
around the nave, turned, with a margin, each naming every field, so that every pixel blends each of them, the worst
case. `render.lighting`, in milliseconds, one run each, other programs compiling beside the first rows:

| Resolution | Preset | Before (`main`) | The scene's light alone | 1 place | 16 places |
|---|---|---|---|---|---|
| 1920×1080 | Low | 0.182 | 0.161 | 0.213 | 0.355 |
| 1920×1080 | Medium | 0.138 | 0.152 | 0.170 | 0.386 |
| 1920×1080 | High | 0.140 | 0.156 | 0.175 | 0.372 |
| 1920×1080 | Ultra | 0.128 | 0.142 | 0.159 | 0.303 |
| 3840×2160 | Low | 0.603 | 0.663 | 0.786 | 1.268 |
| 3840×2160 | Medium | 0.533 | 0.583 | 0.677 | 1.335 |
| 3840×2160 | High | 0.535 | 0.583 | 0.688 | 1.302 |
| 3840×2160 | Ultra | 0.530 | 0.582 | 0.619 | 1.129 |

When these were measured, the scene's light was itself one of the volumes each pixel blended (a volume standing
everywhere): the 0.015 ms at 1080p and 0.05 ms at 4K between the first two columns. Since then it is blended once a
frame into what every pixel starts from ([rendering.md](architecture/rendering.md#the-ambient-light-by-place)): a
scene without places should cost what `main` did, and each count of places one volume less than its column says.
**Not measured again**: the figures are small enough to wait for the next series of measurements.

What it means for the games:

- **A place's ambient light costs what a fog volume does**
  ([Height fog](#height-fog-197-december-2026)): about 0.02 ms at 1080p and 0.1 ms at 4K for the first, about 13 µs
  and 45 µs for each more in view, wherever it stands. A level's few places cost hundredths of a millisecond; 32,
  the most the frame takes, about 0.4 ms at 1080p.
- **Low keeps its target**: on the GPUs of [ADR 0011](decisions/0011-hardware-targets.md), about a twentieth of this
  one, a level's few places would cost around 0.5 to 1 ms at 1080p, to confirm on the hardware
  ([issue #105](https://github.com/PolyFacto/Fresnel/issues/105)).
- The volumetric fog's cells blend the places too, a hundred times fewer than the pixels: not measured apart (the
  nave has no fog).

### Reflections by place ([#249](https://github.com/PolyFacto/Fresnel/issues/249), December 2026)

A volume's look sets the roughness reflections fade out at (`reflection_max_roughness`, 0.6 by default, up to 1).
Above 0.6 more of the screen sends rays, and wider lobes are gathered from the same thirteen rays. Measured before
choosing how high it may go, by a temporary change, not kept, forcing the value.

**Cost**: same machine and demo as for the quality presets (showcase, `--measure`, the nave as it is, VSync off),
Windows 11, 2026-12-15, 1920×1080, one run each: the rays (`render.reflections.trace`), the gathering
(`render.reflections.gather`), in milliseconds. At 1 every pixel of the screen reflects: the worst a place can ask.

| Preset (rays) | Max roughness 0.6: rays, gathering | Max roughness 1: rays, gathering |
|---|---|---|
| Medium (half, 32 steps) | 0.098, 0.065 | 0.211, 0.158 |
| High (half, 32 steps) | 0.099, 0.067 | 0.211, 0.162 |
| Ultra (full, 32 steps) | 0.328, 0.067 | 0.759, 0.158 |

**Steadiness**: the light test's view 28 (every light under the moon, with the reflections), High, no anti-aliasing,
1280 × 720 (`--capture-run=28 --anti-aliasing=off [--pan-px=1]`, then `fresnel_tools steadiness`;
[how it works](architecture/rendering.md#steadiness)). The share of the pixels whose luma varies by 4, 8 and 16
levels of 255 or more:

| Max roughness | Still camera, 4 | Panning, 4 | Panning, 8 | Panning, 16 |
|---|---|---|---|---|
| 0.6 | 0.01 % | 0.72 % | 0.32 % | 0.16 % |
| 0.8 | 0.01 % | 0.95 % | 0.47 % | 0.24 % |
| 1 | 0.01 % | 1.13 % | 0.53 % | 0.27 % |

What it means for the games:

- **A place where everything reflects costs this GPU 0.37 ms at 1080p for 0.17**, at Medium and High; 0.92 ms for
  0.40 at Ultra. About what a wet floor costs
  ([above](#screen-space-reflections-193-december-2026)), for the whole screen. Not measured at 4K.
- **A still picture stays still; panning, a third to a half more pixels vary**, all on the small rough metal that
  starts to reflect (the barrel's hoops, the brazier's legs and bowl), at half resolution, as the edges of what
  polished surfaces mirror already do. The pictures show no blotches: the plaster wall, at 1, shows faint rings of a level
  or two of 255, seen only in a difference of two captures.
- **The max roughness may go up to 1**, a place's choice and cost: the default stays 0.6, and a volume raises it
  where rough metal should reflect.

## Volumes

The volumes' weights at the reference point, each frame ([volumes.md](architecture/volumes.md#the-weights-each-frame)):
every volume's distance to the point, its weight, and the sort of those weighing something by priority. The GPU is
not involved.

| Command | Gives |
|---|---|
| `cargo bench -p fresnel_volumes --bench weights` | Time of weighing 100 volumes (turned boxes, cylinders, spheres, a few global volumes, margins of 6 m) spread over a 100 m square, against one point |

### First measure ([#187](https://github.com/PolyFacto/Fresnel/issues/187), December 2026)

Same machine as M1 (Intel Core i9-9900K), Windows 11, rustc 1.100.1, release profile, 2026-12-13.

| Volumes | Weighing |
|---|---|
| 100 | 1.35 µs |

- **Volumes cost nothing worth counting**: 100, several times what a level holds, take less than a ten-thousandth of a
  60 Hz frame. No spatial index is needed, as ADR 0080 expected.
- The exclusive stage around it (reading the reference, swapping the weights into the resource) adds a few
  microseconds of the schedule's own cost; the profiling overlay shows it as `volumes.weigh`.
