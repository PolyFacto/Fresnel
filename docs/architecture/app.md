# Application loop

> Crate `fresnel_app`. Decisions: [ADR 0011](../decisions/0011-hardware-targets.md),
> [ADR 0012](../decisions/0012-multiplayer-ready-architecture.md), [ADR 0019](../decisions/0019-main-loop.md).

## Goals

- The game plays the same at any frame rate: the simulation runs at a fixed timestep, and the display draws
  between two ticks.
- The simulation runs headless (tests, replays, dedicated server), without window, GPU, audio or input.
- Player input reaches the simulation as commands, each press seen by one tick, at any frame rate.
- The same seed and the same input commands replay the same game, on any number of threads.

## Usage

```rust
let jobs = JobSystem::new()?;
let mut app = App::new(AppSettings::new(seed)); // 60 Hz, at most 8 ticks per frame
app.add_rng_stream::<LootRng>();
app.add_input_stream::<PlayerCommand>();

let (schedule, world) = app.simulation_mut();
let gameplay = schedule.add_stage("gameplay.simulation");
schedule.add_system(world, gameplay, "gameplay.movement", movement);

let (schedule, world) = app.input_mut();
let input = schedule.add_stage("gameplay.input");
schedule.add_system(world, input, "gameplay.send_commands", send_commands);

let (schedule, world) = app.presentation_mut();
let effects = schedule.add_stage("gameplay.presentation");
schedule.add_system(world, effects, "gameplay.hit_flashes", hit_flashes);

// Windowed: fresnel_platform::run adds the renderer's systems after the game's, then calls
// app.frame(frame_duration, &jobs) once per displayed frame.
app.send_input(PlayerCommand::Attack);
fresnel_platform::run(&mut app, &jobs, WindowSettings::new("My game"))?;

// Headless: ticks back to back.
app.run_ticks(3_600, &jobs)?;
```

| `App` operation | Does |
|---|---|
| `simulation_mut()` / `input_mut()` / `presentation_mut()` | The schedule and the world, to add stages and systems |
| `world()` / `world_mut()` | The world, to set up entities and resources |
| `add_rng_stream::<S>()` | Starts the random stream `S` from the seed (resource `RngStream<S>`) |
| `add_input_stream::<C>()` | Lets the simulation receive commands of type `C` (resource `InputCommands<C>`) |
| `send_input(command)` | Queues a command for the next tick |
| `add_phase_hook(hook)` | Runs `hook` on the world before each run of the input schedule and before the presentation |
| `add_tick_events::<E>()` | Lets the simulation send events of type `E` that the presentation reads once each (resource `TickEvents<E>`, [below](#tick-events)) |
| `frame(elapsed, &jobs)` | For each tick that falls due, runs the input schedule then the tick; then the presentation once; returns `FrameSteps` |
| `run_ticks(n, &jobs)` | Runs `n` ticks, simulation only |
| `next_tick()` | The next tick's number, which is also the number of ticks run |

### What systems read

| Resource | Read by | Gives |
|---|---|---|
| `SimulationTime` | Simulation | `tick()`: the tick running; `step_secs()`: its fixed duration |
| `FrameTime` | Presentation | `interpolation()`: in `[0, 1)`, where the frame stands between two ticks; `frame_secs()`: the real frame duration (cosmetic effects only) |
| `InputCommands<C>` | Simulation | `current()`: the commands of the running tick, in the order sent |
| `InputCommands<C>` (`ResMut`) | Input schedule | `send(command)`: for the tick about to run |
| `Actions` | Input schedule, presentation | The player's actions ([input.md](input.md)) |
| `RngStream<S>` (`ResMut`) | Simulation | An `Rng`: `next_u64`, `next_u32`, `next_f32`, `below(n)`, `range_f32(a..b)` |

### Tick events

The simulation tells what happened in a tick (a ball hit a rail, a door opened) through `TickEvents<E>`, added by
`app.add_tick_events::<E>()`; the presentation plays it (a sound, a flash). A frame runs zero, one or several ticks,
so each side reads its own share:

| `TickEvents<E>` | Read by | Gives |
|---|---|---|
| `send(event)` (`ResMut`) | Simulation | Adds an event to the running tick's |
| `current()` | Simulation | The running tick's events, in the order sent |
| `of_frame()` | Presentation | The events of every tick since the previous presentation: each event once, none missed |

The events are kept until the presentation has read them; a headless run (no presentation) keeps only the running
tick's, so nothing grows; a tick run again drops what its first run sent. `BallEvents` and `TriggerEvents`
([physics.md](physics.md#the-ball)) are tick events ([ADR 0063](../decisions/0063-sounds-in-the-world.md)).

Simulation systems never read `FrameTime`, the wall clock, the window or raw input
([coding conventions](../process/coding-conventions.md#simulation-rules-multiplayer-and-replays)).

### Positions and interpolation

`Position` is the engine's component for where an entity stands in the world, in meters
([ADR 0026](../decisions/0026-sprite-renderer.md)). It keeps the position at the start of the tick too, which
the app records itself: the simulation's first stage, `app.track_positions`, copies every `current` position
in parallel before the game's stages run.

| `Position` | Does |
|---|---|
| `Position::new(point)` | Stands at `point`, as if it had been there since the previous tick: appears without sliding in |
| `current` | Where the entity stands: the simulation reads and moves it |
| `previous()` | Where it stood when the tick began |
| `teleport(point)` | Moves it at once: drawn there from the next frame, without sliding from where it was |
| `interpolated(t)` | `previous + (current - previous) × t`: where to draw it, `t` being the frame's `interpolation()` |
| `drawn_position(world, entity)` | An entity's `interpolated` position at the world's `FrameTime` (its `current` without one), `None` without a `Position`: where sounds following it are heard from, where volumes are weighed when it is their reference |

The engine gives the factor and the two positions; the presentation draws in between (the sprite renderer does
it for every sprite, [rendering.md](rendering.md#sprites)). The drawn position lags the simulation by at most
one tick (16.7 ms at 60 Hz). Entities with no place in the world (rules, timers, quests) have no `Position`
and cost nothing.

Scene files write a position as its point, `Position: (2.0, 3.0, 0.0)` ([scenes.md](scenes.md)): `fresnel_app`
depends on `fresnel_assets` for it, which depends on no presentation crate.

Other values that must move smoothly (a rotation, a health bar) follow the same pattern: the simulation keeps
their state at the previous tick, the presentation blends.

### Input schedule

A game defines its command types (`enum PlayerCommand { Move { .. }, Attack }`). The systems of the **input
schedule** read the player's actions ([input.md](input.md)) and the cursor, and `send` the commands of the tick
about to run; `App::send_input` sends one from outside the schedules (tools, tests). A command is seen by the
next tick that runs, and by that tick only.

The input schedule runs before **each** tick of a frame, not once per frame: at 30 FPS a frame runs two ticks,
and a held direction sent once per frame would only move the player in the first. A frame that runs no tick runs
no input schedule: what the player did waits for the next tick. `run_ticks` never runs it: headless runs and
replays receive their commands already made.

**Phase hooks** (`add_phase_hook`) let an engine crate prepare its resources before each run of the input
schedule and before the presentation: `fresnel_input` uses one so that a press is seen once by the ticks and
once by the frames. Hooks are plain functions run in the order added.

Provisional until networking: one local player, no player identity.

### Random streams

One marker type per use of randomness, named by a constant:

```rust
struct LootRng;
impl RngStreamName for LootRng { const NAME: &'static str = "gameplay.loot"; }

fn drops(mut rng: ResMut<RngStream<LootRng>>, /* .. */) {
    if rng.next_f32() < DROP_CHANCE { /* .. */ }
}
```

- Each stream starts from the app's seed and its name: drawing more numbers in one never changes the others.
- Systems with different streams run in parallel; systems sharing a stream run in a fixed order.
- A stream is read in sequence: a parallel loop (`par_for_each_mut`) cannot draw from it. Per-entity random
  numbers in parallel loops will come with the first game that needs them.
- The name chooses the stream: renaming it changes the numbers (and breaks old replays), renaming the type does
  not.

## How it works

### Fixed timestep

`FixedTimestep::advance(elapsed)` adds the frame's real duration to the time not simulated yet, kept as an integer
in units of `1 / (tick_rate × 10^9)` second: a tick is 10^9 units at any rate, so 60 Hz is exact and one second of
frames always runs `tick_rate` ticks. Whole ticks run; the remainder carries over, and its fraction of a tick is
the interpolation factor.

| Frame | At 60 Hz |
|---|---|
| 240 Hz display (4.2 ms) | 0 ticks three frames out of four, 1 the fourth; interpolation 0.25, 0.5, 0.75, 0 |
| 30 Hz display (33.3 ms) | 2 ticks per frame |
| 2-second hitch | 8 ticks run, 112 dropped; the next frame runs 1 tick again |

**Spiral-of-death clamp**: a frame runs at most `max_ticks_per_frame` ticks. Without it, a machine that cannot
keep up runs more ticks per frame, which makes frames longer, which makes more ticks due. The dropped ticks are
returned in `FrameSteps::dropped_ticks`, counted (`app.dropped_ticks`), and reported in a warning at most every
5 seconds. The game slows down instead of freezing.

### Ticks

In a frame, before each tick, the app runs its phase hooks and the input schedule. Then it sets
`SimulationTime`, lets each input stream expose the commands sent since the previous tick (and drop those of the
previous one), and runs the simulation schedule. Resources are updated in place: a tick allocates
nothing beyond what its systems do.

If a stage fails (a system needs a missing resource), the tick does not count: `next_tick()` stays, the frame's
remaining ticks and its presentation do not run. A tick run again sees its commands again, and those sent since.

### Windowed runs

`fresnel_platform::run` opens the window and calls `frame` once per displayed frame, with the real time since
the previous frame; frames keep running while the window is minimized, so the simulation keeps pace
([platform.md](platform.md)).

### Headless and dedicated server

`fresnel_app` depends on `fresnel_core`, `fresnel_jobs` and `fresnel_ecs` only: a server binary built on it links
no rendering, audio or windowing. `run_ticks` runs ticks back to back (tests, replays, tools); a server pacing
ticks to real time will call `frame` in a loop, with no presentation systems, and sleep until the next tick.

## Profiling

| Name | Kind | Meaning |
|---|---|---|
| `app.frame` | Zone | A frame: its ticks and its presentation |
| `app.input` | Zone, nested in `app.frame` | The phase hooks and the input schedule before a tick, with the zones of its stages |
| `app.tick` | Zone, nested in `app.frame` in windowed runs | One simulation tick, with the zones of its stages |
| `app.track_positions` | Zone (a stage), nested in `app.tick` | Recording each `Position` as where it stood when the tick began |
| `app.ticks` | Counter | Ticks run |
| `app.dropped_ticks` | Counter | Ticks dropped by the spiral-of-death clamp |

## Verification

- Unit tests of the timestep: fast frames (no tick, interpolation rising), slow frames (several ticks), one second
  of frames at 30 to 1,000 Hz running exactly 60 ticks, the clamp, saturation on an endless frame.
- Unit tests of `Position`: a new position has not moved, interpolation from the previous tick to the current
  one (exact at both ends, so that a still entity never wavers), teleports, and the previous position recorded
  at the start of each tick.
- Unit tests of the input schedule: it runs before each tick of a frame and its commands reach that tick, phase
  hooks run before each phase, `run_ticks` runs neither; commands reach the next tick only, a tick run again
  after a failure sees its commands again.
- Integration test (`tests/determinism.rs`) on the demo's arena (about two thousand wanderers spawned, moved in
  parallel and despawned, two random streams, scripted input commands): the same seed gives the same world on
  one and on four workers, another seed another world, and frames of 240 Hz, 144 Hz, 30 Hz and 250 ms hitches
  give the same world as ticks run back to back.
- Integration test (`tests/stress_determinism.rs`) on the stress scene (2,000 enemies reading their neighbours
  through a spatial grid): the same seed gives the same horde on one and on four workers, another seed another
  horde, killed enemies respawn without changing its size, and an order to replace the horde gives one of the
  size ordered, with none of the previous enemies.
- Demo: `cargo run -p fresnel_app --example headless_demo --release [-- <seed>]`.

## Performance

The stress scene (a horde of 10,000 to 100,000 enemies, run headless) is the reference measurement of the
simulation side: tick time and time per system, with the baseline of each milestone, in
[performance.md](../performance.md). The sprite stress demo of `fresnel_platform` draws the same horde in a
window, at 60 ticks per second.
