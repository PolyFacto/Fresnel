# ECS

> Living document. Implemented in `fresnel_ecs`, following [ADR 0007](../decisions/0007-in-house-archetype-ecs.md)
> and [ADR 0018](../decisions/0018-system-scheduling.md).
> Storage: [issue #9](https://github.com/PolyFacto/Fresnel/issues/9). Queries: [issue #10](https://github.com/PolyFacto/Fresnel/issues/10).
> Systems and schedule: [issue #11](https://github.com/PolyFacto/Fresnel/issues/11).

## Goals

- Thousands of active entities per simulation tick (reference target in [overview.md](overview.md#ecs-in-house)).
- Iteration reads contiguous arrays: one array per component, no gaps, no pointer chasing.
- A handle to a despawned entity is always detected, even once its slot is reused.

## Usage

```rust
struct Position { x_m: f32, y_m: f32 }
impl Component for Position {}
struct Burning;
impl Component for Burning {}

let mut world = World::new();
let enemy = world.spawn((Position { x_m: 0.0, y_m: 0.0 }, Health(100)));
world.insert(enemy, Burning)?;            // moves the entity to the archetype {Position, Health, Burning}
world.get_mut::<Health>(enemy).expect("enemies have health").0 -= 10;
let burning = world.remove::<Burning>(enemy)?; // Some(Burning), moves it back
world.despawn(enemy)?;                    // every copy of `enemy` is now stale
```

| Operation | Result | Cost |
|---|---|---|
| `spawn(bundle)` | New `Entity` | One push per component, no lookup after the bundle type's first spawn |
| `despawn(entity)` | `Err(NotAlive)` if stale | Drops the components; the table's last row fills the hole |
| `insert(entity, c)` | Old value if the entity had one | Replaces in place, or moves the entity to another archetype |
| `remove::<C>(entity)` | The value, or `None` | Moves the entity to another archetype |
| `get` / `get_mut` | `None` if stale or absent | Two lookups (component id, column) |
| `is_alive`, `len`, `is_empty` | | Constant time |

- **Components** opt in with `impl Component for T {}` (`Send + Sync + 'static`). The explicit opt-in keeps room for
  per-component metadata later (serialization for saves and replication, [ADR 0012](../decisions/0012-multiplayer-ready-architecture.md)).
  Zero-sized components (tags) cost no memory per entity.
- **Bundles** are tuples of up to 8 distinct components, or `()`. A bundle naming a component twice is a bug in the
  calling code: `spawn` panics with the bundle and component names.
- **Errors**: an operation on a stale handle returns `Error::NotAlive`, never panics. `get` returns `None`.

### Queries

```rust
// Created once and reused every frame. Systems take a `Query` parameter instead (see below).
let mut movers = QueryState::<(&mut Position, &Velocity), Without<Frozen>>::new(&mut world);

for (position, velocity) in movers.iter_mut(&mut world) {
    position.x_m += velocity.x_m_per_s * dt_secs;
}
movers.par_for_each_mut(&mut world, &jobs, BATCH_LEN, |(position, velocity)| { /* same, in parallel */ });

let mut targets = QueryState::<(Entity, &Health, Option<&Shield>), With<Enemy>>::new(&mut world);
for (entity, health, shield) in targets.iter(&world) { /* read only: a shared `&World` is enough */ }
```

| Query data | Yields | Entities visited |
|---|---|---|
| `&C` / `&mut C` | The component, read or written | Those that have `C` |
| `Option<Q>` | `Some` of what `Q` yields, or `None` | All |
| `Entity` | The entity's handle | All |
| `(Q1, Q2, ..)`, up to 8 | A tuple | Those every element visits |

| Filter | Entities visited |
|---|---|
| `()` (default) | No condition |
| `With<C>` / `Without<C>` | Those that have / do not have `C`, without reading it |
| `(F1, F2, ..)`, up to 8 | Those every filter lets through |

| `QueryState` operation | World borrow | Query data |
|---|---|---|
| `iter(&world)` | Shared | Read only (no `&mut C`): checked at compile time |
| `iter_mut(&mut world)` | Exclusive | Any |
| `par_for_each(&world, &jobs, batch_len, f)` | Shared | Read only |
| `par_for_each_mut(&mut world, &jobs, batch_len, f)` | Exclusive | Any |
| `par_map_into(&world, &jobs, batch_len, &mut vec, f)` | Shared | Read only |

- **Aliasing**: a query names each component at most once. `(&mut Position, &Position)` would hand out two
  references to one value, one of them mutable: `QueryState::new` panics with the query and component names. Rust cannot
  reject it at compile time for generic tuples; checked once at creation, it costs nothing per iteration. Filters
  may name a component the data names (`(&mut Health, With<Health>)`).
- **One world per query**: a query caches archetype ids of the world it was created for; using it with another
  world panics instead of reading the wrong columns.
- **Parallel loops**: each entity's item goes to exactly one call of `f`. The result does not depend on the
  threads as long as `f` writes only the entity's own components ([coding conventions](../process/coding-conventions.md#simulation-rules-multiplayer-and-replays)).
  Choose `batch_len` as for `parallel_for` ([jobs.md](jobs.md#usage)): a batch should take a few microseconds.
- **Gathering into a buffer**: `par_map_into` sets a `Vec` to `f` of every item, in parallel, `vec[i]` being the
  value of the `i`-th item `iter` yields. The way to hand a component to code that wants a contiguous slice (the
  spatial grid of [physics.md](physics.md), GPU buffers). Nothing is allocated once the `Vec` has grown.
- **Storing a query** in a struct: name its references with `'static`, as in
  `QueryState<(&'static mut Position, &'static Velocity)>`. Items still borrow the world only for the iteration.
- **Order**: rows come archetype by archetype, in an order that changes with every spawn, despawn or move. Sort by
  `Entity` when an order matters; among live entities, `Entity::index()` (a `u32`, the entity's slot) sorts the
  same way and packs into a wider sort key (the sprite renderer's draw order).

### Systems and schedule

```rust
fn steer(mut enemies: Query<(&Position, &mut Velocity)>) { /* ... */ }

fn movement(mut movers: Query<(&mut Position, &Velocity)>, time: Res<SimTime>) {
    for (position, velocity) in movers.iter_mut() {
        position.x_m += velocity.x_m_per_s * time.dt_secs;
    }
}

fn deaths(enemies: Query<(Entity, &Health)>, mut stats: ResMut<Stats>, mut commands: Commands) {
    for (entity, health) in enemies.iter() {
        if health.0 <= 0 { stats.deaths += 1; commands.despawn(entity); }
    }
}

let mut schedule = Schedule::new();
let simulation = schedule.add_stage("gameplay.simulation");
schedule.add_system(&mut world, simulation, "ai.steer", steer);
let movement = schedule.add_system(&mut world, simulation, "physics.movement", movement); // after steer
schedule.add_system(&mut world, simulation, "combat.deaths", deaths);  // parallel with both
loop {
    schedule.run(&mut world, &jobs)?; // every tick
}
```

A system is a function, or a closure, whose parameters (up to 8) say what it reads and writes:

| Parameter | Gives | Reads | Writes |
|---|---|---|---|
| `Query<Q, F>` | Iteration over entities, as `QueryState` | Components `Q` reads | Components `Q` writes |
| `Res<R>` | The resource `R` | `R` | |
| `ResMut<R>` | The resource `R`, mutably | | `R` |
| `Commands` | Changes applied at the end of the stage | | |
| `&JobSystem` | The job system, for `par_for_each` inside the system | | |

| `Query` operation | Items | Query data |
|---|---|---|
| `iter()` | Shared, several iterations at once | Read only |
| `iter_mut()` | Borrow the query mutably | Any |
| `par_for_each(&jobs, batch_len, f)` | As `QueryState::par_for_each` | Read only |
| `par_for_each_mut(&jobs, batch_len, f)` | As `QueryState::par_for_each_mut` | Any |
| `par_map_into(&jobs, batch_len, &mut vec, f)` | As `QueryState::par_map_into` | Read only |

- **Parallelism**: two systems of a stage run at the same time if neither writes a component or resource the
  other reads or writes, and no constraint orders them. Conflicts are by type: two systems writing `Position` of
  disjoint entities (`With<Player>` / `Without<Player>`) still run one after the other.
- **Order**: conflicting systems run in the order they were added. `schedule.order(first, then)` changes it, or
  orders systems that do not conflict (a constraint between stages, or one that closes a cycle, is an error).
  The order never depends on the threads.
- **Stages** run one after the other, in the order they were added; each applies its systems' commands before
  the next starts. Simulation and presentation are separate schedules: the fixed-timestep loop runs the first
  0..n times per frame, the second once ([ADR 0018](../decisions/0018-system-scheduling.md), [app.md](app.md)).
- **Heavy systems** also split their own loop (`&JobSystem` parameter and `par_for_each_mut`): a frame never ends
  before its longest system.
- **Errors**: a stage whose systems need a resource the world does not hold fails with
  `Error::MissingResource` before running (earlier stages have run). Two parameters of one system that conflict
  (`Query<&mut Health>` and `Query<&Health>`) make `add_system` panic with the system and type names: a bug in the
  calling code. A schedule runs on the world its systems were added for, and panics on another.
- **Panics** in a system are resumed by `run` once the stage's other systems have finished or been skipped; the
  later stages do not run, and the commands recorded so far apply at the end of the stage's next run.
- **Exclusive systems** (`schedule.add_exclusive_system(stage, name, |world, jobs| ..)`) take the whole world:
  they run after the stage's other systems and its commands, one after the other, in the order added. For what no
  parameter list can declare: scripts, which reach any component ([ADR 0060](../decisions/0060-script-api.md)).
  Nothing runs beside them, so they stay rare.

### Resources

```rust
struct SimTime { dt_secs: f32 }
impl Resource for SimTime {}

world.insert_resource(SimTime { dt_secs: 1.0 / 60.0 }); // returns the replaced value, if any
world.resource_mut::<SimTime>().expect("inserted above").dt_secs *= 0.5;
let time = world.remove_resource::<SimTime>();
```

A world holds at most one value per resource type: simulation time, random number streams, settings. Types opt
in as components do. Systems reach them through `Res` and `ResMut`.

### Commands

`Commands` records changes to the world's structure while systems run: `spawn(bundle)`, `despawn(entity)`,
`insert(entity, component)`, `remove::<C>(entity)`, and `add(|world| ..)` for anything else. They apply at the end
of the stage, system by system in plan order, then in recording order: the same handles at every run.

- A deferred spawn returns no handle (it does not exist yet). To spawn an entity and link it to another, record a
  closure with `add`, which spawns and uses the handle there.
- A command on an entity no longer alive when it applies (despawned by an earlier command) does nothing.

`world.entity_at(index)` gives the live entity in a slot, if any, and `entity.generation()` its generation: with
`entity.index()`, what scripts encode an entity's number from.

## How it works

- **Entities**: a handle is a 32-bit index (a slot of the world's allocator) and a 32-bit non-zero generation. A
  slot stores its current generation and the entity's location (archetype, row). Despawning increments the
  generation, so old handles no longer match, and pushes the slot on a free list for reuse. A slot whose generation
  would overflow (after 4 billion entities in it) is retired, never reused. `Option<Entity>` is 8 bytes, like
  `Entity`.
- **Component registry**: each component type gets a dense `ComponentId` on first use, with its metadata (name for
  diagnostics, constructor of an empty column).
- **Archetypes**: one per set of components, found by its sorted list of ids. Each holds a **table**: one row per
  entity, one column per component, the column order following the sorted ids. A column is a `Vec<C>` held as a
  `Box<dyn Column>`; typed access downcasts it back (one type id comparison), so moving rows and reading columns
  need no `unsafe` code (only mutable access through a shared world does, see below).
- **Removing a row** (despawn, or an entity moving away) swap-removes it in every column: the table's last entity
  takes the freed row, and its location is updated. Tables stay dense; rows are not stable across changes.
- **Moving between archetypes**: inserting component `c` into an entity of archetype `A` moves its row to the
  archetype `A + c`: each column value is swap-removed from `A` and pushed to the matching column of the target,
  then `c` is pushed. Removing works the other way round, handing the removed value to the caller. One dynamic call
  per component and per move.
- **Archetype graph**: each archetype caches, per component, the archetype reached by inserting or removing it. The
  first transition creates the edge (and the reverse one); every later move follows it with one hash lookup.
- **Bundles**: the first spawn of a bundle type computes its archetype and the column of each tuple field; later
  spawns look up the bundle type once, then push each field to its column.

- **Queries**: a query resolves its component ids once, at creation, and keeps the list of archetypes it visits,
  with each element's column there (its *plan*). Archetypes are never removed, so each use only examines the
  archetypes created since the previous one. Iterating an archetype downcasts each column the query needs once,
  then walks plain slices: the per-entity work is reading the next value of a few slices, as in a loop over
  vectors.
- **Mutable access through a shared world**: two systems running at the same time may write different columns
  of the same table, which Rust's borrows cannot express. Each column (and each resource) lives in a
  `SharedCell`, which hands out mutable access through a shared reference under a contract: no other reference
  to the value meanwhile. This is the crate's only `unsafe` code, in a few documented functions; a query upholds
  the contract through the world borrow it takes (exclusive for `QueryState::iter_mut`) or, for a system,
  through the schedule. A query never names a component twice (checked at creation), so its elements never
  alias.
- **Parallel loops**: the matching archetypes are split in halves recursively with `JobSystem::join`; each
  archetype's rows are then cut into batches with `JobSystem::parallel_for_split`, every column cut at the same
  row. `par_map_into` cuts its output slice along: at the row where the archetypes split, then with each batch.

- **Systems**: `add_system` turns the function into a system: it creates each parameter's state (the query cache,
  the resource id, the command queue) and merges what each parameter reads and writes into the system's access,
  rejecting conflicts between parameters. The access comes from the parameter types: a system has no other way
  to reach the world.
- **Planning a stage**: a topological sort of the ordering constraints that keeps the order of addition among
  systems no constraint orders; each system then depends on every earlier system it conflicts with or is
  constrained after. The plan becomes a `fresnel_jobs::DependencyGraph` of the systems, rebuilt only when systems
  or constraints change.
- **Running a stage**: the schedule checks the systems' resources, then visits the graph on the job system with a
  function that borrows the world for that run only: each system runs once all its dependencies have finished.
  The world is shared with every system, which is sound because conflicting systems never overlap and each
  reaches only what its access names. Then the stage applies every system's commands, in plan order. A run
  allocates nothing beyond what commands and systems do themselves.

## Determinism

The storage holds no hidden randomness: the same sequence of operations always gives the same handles, the same
archetypes and the same row order. Simulation code must still not depend on row order, which changes with every
removal; sort by `Entity` (whose order is stable) when an order matters. Hash maps are only used for lookups,
never iterated.

The schedule keeps it that way: systems that conflict always run in the same order (the order of addition, or
the constraints), and commands apply in plan order, never in the order threads finish. Systems that run at the
same time share nothing they write, so which one finishes first changes nothing.

## Profiling

With the `profiling` feature (which enables `fresnel_core`'s):

| Name | Kind | Meaning |
|---|---|---|
| `ecs.spawned` | Counter | Entities spawned |
| `ecs.despawned` | Counter | Entities despawned |
| `ecs.archetype_moves` | Counter | Entities moved between archetypes by `insert` or `remove` |
| *stage name* | Zone | A stage's run: its systems, then its commands, on the thread calling `Schedule::run` |
| *system name* | Zone | One run of a system, on the worker that ran it (nested in `jobs.busy`) |
| `ecs.commands` | Zone, nested in the stage's | Applying the stage's commands |

Stage and system names follow the `area.what` convention (`gameplay.simulation`, `physics.movement`), so a frame's
profile reads as the game's own structure.

A high `ecs.archetype_moves` count per frame points at components toggled every frame: a cost ADR 0007 asks to
watch. A boolean field, or a sparse-set storage for that component, may then be the better tool.

## Verification

`cargo test -p fresnel_ecs`:

- queries: required, optional and entity data, `With`/`Without` filters, writes visible afterwards, archetypes
  created after the query, despawned entities, each aliasing case rejected, use with another world rejected; a
  `compile_fail` doctest checks that a query that writes cannot iterate over a shared world;
- parallel queries, on 1 and 4 workers with batches of 1, 7 and 1,000 rows over several archetypes (one of them
  empty): every entity visited exactly once, filters applied, the right rows read. Checked by mutation: cutting
  the archetype list or a batch at the wrong place makes them fail;

- lifecycle (spawn, despawn, empty entities, tags, bundles in any field order, duplicate components);
- stale handles: rejected by every operation, never reaching the entity that reuses their slot, unique across reuses;
- moves: values kept through insert/remove round trips, neighbours left intact by swap-removes;
- drops: every component dropped exactly once (despawn, replace, remove, world drop), never during a move;
- a model test: 20,000 seeded random operations, checked against a plain list of what each entity should hold,
  and against what a query created at the start (its cache updated as archetypes appear) yields. Checked by
  mutation: shifting a column index or skipping a location update makes it fail;
- schedule, on 1 and 4 workers: 8 systems over components and resources with a known conflict table, run
  hundreds of times, each checking that no system it conflicts with is running (and the data it reads, written
  in the expected order). Checked by mutation: dropping the dependencies between conflicting systems makes it
  fail. Also: constraints hold between systems that do not conflict, conflicting systems run in the order of
  addition unless constrained, cycles and constraints across stages are rejected (the schedule unchanged), a
  stage sees the earlier stages' commands, a missing resource stops the run at its stage, conflicting
  parameters of one system are rejected, systems run parallel loops;
- planning (unit tests): no dependency between systems that do not conflict, dependencies on the earlier
  conflicting ones, constraints reordering and linking systems;
- commands: applied at the end of the stage, no effect on entities no longer alive, closures, and the same
  handles at every run when parallel systems spawn;
- resources: insert, replace, read, write, remove, in the world and through systems;
- profiling (with the feature): a zone per stage, system and command application.

**Miri** runs the crate's tests (with smaller sizes) in CI, in the **Concurrency (Linux)** job: it reports
undefined behavior in the `unsafe` core, including data races between systems
(`cargo +nightly miri test -p fresnel_ecs`, about 90 s).

## Performance

Measured with `cargo bench -p fresnel_ecs` (release, Windows desktop, Intel Core i9-9900K, December 2026), entities
holding `(Position, Velocity)`, per entity:

| Operation | 10,000 entities | 100,000 entities |
|---|---|---|
| Spawn, fresh world (tables and allocator grow) | 32 ns | 42 ns |
| Spawn, reused slots | 27 ns | 28 ns |
| Despawn | 11 ns | 12 ns |
| Insert a third component (archetype move) | 66 ns | 76 ns |
| Remove it (archetype move) | 63 ns | 73 ns |
| Insert a component the entity has (replace, no move) | 26 ns | 26 ns |

A frame that spawns, despawns or toggles a component on 1,000 entities spends well under 0.1 ms on it. The
replace case is the fixed cost of an operation on one entity: the hash lookup of the component type, the entity's
location and the column search; the archetype move adds about 40 ns.

Queries, measured with `cargo bench -p fresnel_ecs --bench query` (same machine, December 2026), total time per
loop:

| Loop | 10,000 entities | 100,000 entities |
|---|---|---|
| Sum one `f32` field of `Position`: query | 8.6 µs | 86 µs |
| Same over a `Vec<Position>` (baseline) | 8.6 µs | 86 µs |
| `Position += Velocity × dt`: query | 13.2 µs | 135 µs |
| Same over two `Vec`s (baseline) | 14.6 µs | 148 µs |
| Same query, entities spread over 32 archetypes | 14.3 µs | 137 µs |
| Same query, `par_for_each_mut` (16 workers, batches of 4,096) | 14.9 µs | 33 µs |

- A query costs what a loop over plain vectors costs: about 1.3 ns per entity for the update, 0.1 ms for
  100,000 entities. The read loop is bound by the latency of the floating-point additions, in both cases.
- Spreading the entities over 32 archetypes adds 1 to 2 µs in total: a few tens of nanoseconds per archetype.
- In parallel, 100,000 entities take 4.1× less time: this update does three additions per entity, so memory
  bandwidth limits the gain (as for `parallel_for`, see [jobs.md](jobs.md#performance)); heavier work per entity
  scales further. At 10,000 entities the light update is too short to share: the fixed cost of the parallel loop
  outweighs the gain.

Schedule, measured with `cargo bench -p fresnel_ecs --bench schedule` (same machine, December 2026):

| Benchmark | Time |
|---|---|
| 8 heavy systems on disjoint components (10,000 entities, 8 sines each), 1 worker | 3.90 ms |
| Same, 16 workers | 0.76 ms (×5.2) |
| 64 empty systems, one stage | 14.6 µs (230 ns per system) |
| Spawn 1,000 entities through `Commands` | 105 µs (105 ns per entity) |
| Spawn 1,000 entities with `World::spawn` (baseline) | 25 µs (25 ns per entity) |

- Systems that do not conflict share the cores: 8 equal systems on 16 threads run 5.2× faster. A frame never
  ends before its longest system, so a heavy system also splits its own loop.
- A system costs about 230 ns per run to schedule (the dependency graph's cost per task): 100 systems add
  0.02 ms to a frame.
- A deferred spawn costs four times a direct one (one allocation per command): 1,000 spawns per frame cost
  0.1 ms.

The demo (`cargo run -p fresnel_ecs --example schedule_demo --release --features profiling`) runs a game-like
frame (20,000 enemies, six systems: steering and perception that split their loops, burning, movement, animation,
deaths that despawn and respawn through commands) on one worker and on every worker, and prints a timeline of
when each system ran: **×7.6** on the same machine (12.8 ms → 1.7 ms).

A whole simulation tick (spatial grid, steering among neighbours, movement, damage, deaths and respawns) at
10,000 and 100,000 entities is measured by the stress scene: [performance.md](../performance.md).

## Not covered yet

- Conflicts refined by filters (two systems writing `Position` of `With<Player>` and `Without<Player>` entities
  run at the same time): when a profile shows systems serialized for no reason.
- Exclusive systems (a system with `&mut World`), run conditions, groups of systems ordered together: when a game
  needs them.
- Commands without an allocation each (a typed byte queue): if profiles show deferred spawns to matter.
- Systems written in Luau ([scripting.md](scripting.md)): their access will be built from component ids at run
  time, which the access sets already are.
- `Or` filters, looking up one entity through a query, change detection (components written since a frame): when
  a game needs them.
- Inserting or removing several components in one move, spawning in batches: when a workload shows the need.
- A faster hasher for the component type lookup (a `TypeId` is already a hash): to measure against the queries'
  workloads first.
- Network ids separate from local entities, component serialization ([ADR 0012](../decisions/0012-multiplayer-ready-architecture.md)):
  with the features that need them.
