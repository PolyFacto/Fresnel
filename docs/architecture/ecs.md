# ECS

> Living document. Implemented in `fresnel_ecs`, following [ADR 0007](../decisions/0007-in-house-archetype-ecs.md).
> Storage: [issue #9](https://github.com/PolyFacto/Fresnel/issues/9). Queries: [issue #10](https://github.com/PolyFacto/Fresnel/issues/10).
> Systems ([#11](https://github.com/PolyFacto/Fresnel/issues/11)) come next.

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
// Created once, when the system that uses it starts; reused every frame.
let mut movers = Query::<(&mut Position, &Velocity), Without<Frozen>>::new(&mut world);

for (position, velocity) in movers.iter_mut(&mut world) {
    position.x_m += velocity.x_m_per_s * dt_secs;
}
movers.par_for_each_mut(&mut world, &jobs, BATCH_LEN, |(position, velocity)| { /* same, in parallel */ });

let mut targets = Query::<(Entity, &Health, Option<&Shield>), With<Enemy>>::new(&mut world);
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

| Operation | World borrow | Query data |
|---|---|---|
| `iter(&world)` | Shared | Read only (no `&mut C`): checked at compile time |
| `iter_mut(&mut world)` | Exclusive | Any |
| `par_for_each(&world, &jobs, batch_len, f)` | Shared | Read only |
| `par_for_each_mut(&mut world, &jobs, batch_len, f)` | Exclusive | Any |

- **Aliasing**: a query names each component at most once. `(&mut Position, &Position)` would hand out two
  references to one value, one of them mutable: `Query::new` panics with the query and component names. Rust cannot
  reject it at compile time for generic tuples; checked once at creation, it costs nothing per iteration. Filters
  may name a component the data names (`(&mut Health, With<Health>)`).
- **One world per query**: a query caches archetype ids of the world it was created for; using it with another
  world panics instead of reading the wrong columns.
- **Parallel loops**: each entity's item goes to exactly one call of `f`. The result does not depend on the
  threads as long as `f` writes only the entity's own components ([coding conventions](../process/coding-conventions.md#simulation-rules-multiplayer-and-replays)).
  Choose `batch_len` as for `parallel_for` ([jobs.md](jobs.md#usage)): a batch should take a few microseconds.
- **Storing a query** in a struct: name its references with `'static`, as in
  `Query<(&'static mut Position, &'static Velocity)>`. Items still borrow the world only for the iteration.
- **Order**: rows come archetype by archetype, in an order that changes with every spawn, despawn or move. Sort by
  `Entity` when an order matters.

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
  `Box<dyn Column>`; typed access downcasts it back (one type id comparison), so the storage has no `unsafe` code.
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
- **Mutable access without `unsafe`**: to write several columns of one table at once, the query offers each column
  of the table, once, to its elements in turn; each element keeps the column its plan names. The borrow checker
  then sees disjoint mutable borrows, so the storage still needs no `unsafe` code. This costs a few comparisons
  per column and per archetype, not per entity. Across archetypes, the world's archetype list is split into
  disjoint slices the same way.
- **Parallel loops**: the matching archetypes are split in halves recursively with `JobSystem::join`; each
  archetype's rows are then cut into batches with `JobSystem::parallel_for_split`, every column cut at the same
  row.

## Determinism

The storage holds no hidden randomness: the same sequence of operations always gives the same handles, the same
archetypes and the same row order. Simulation code must still not depend on row order, which changes with every
removal; sort by `Entity` (whose order is stable) when an order matters. Hash maps are only used for lookups,
never iterated.

## Profiling

With the `profiling` feature (which enables `fresnel_core`'s):

| Name | Kind | Meaning |
|---|---|---|
| `ecs.spawned` | Counter | Entities spawned |
| `ecs.despawned` | Counter | Entities despawned |
| `ecs.archetype_moves` | Counter | Entities moved between archetypes by `insert` or `remove` |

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
  mutation: shifting a column index or skipping a location update makes it fail.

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

## Not covered yet

- Systems, resources and deferred commands ([#11](https://github.com/PolyFacto/Fresnel/issues/11)). Running two
  systems in parallel on one world, when they write different components, needs mutable access to different
  columns of the same tables from two threads: the borrows of `iter_mut` cannot express it, and #11 will likely
  need a small, audited `unsafe` core (checked under Miri) underneath the queries' data and filters, which stay.
- `Or` filters, looking up one entity through a query, change detection (components written since a frame): when
  a game needs them.
- Inserting or removing several components in one move, spawning in batches: when a workload shows the need.
- A faster hasher for the component type lookup (a `TypeId` is already a hash): to measure against the queries'
  workloads first.
- Network ids separate from local entities, component serialization ([ADR 0012](../decisions/0012-multiplayer-ready-architecture.md)):
  with the features that need them.
