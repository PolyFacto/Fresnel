# ECS procedure

This document describes how to use the Entity Component System of the engine, through the `fresnel_ecs` crate (see [`overview.md`](../design/overview.md)). It covers declaring components and resources, spawning and despawning entities, adding and removing components, querying them, and what each of these costs, then running systems one tick at a time with schedules, snapshotting and restoring the state of a world, writing it to and reading it from the binary and the text formats, seeing the systems in Tracy and testing the crate.

## 1. Declare components and resources

A component is data attached to an entity; a resource is data the world holds once, outside of any entity. Both are plain types that implement a marker trait by hand, and are named after [`rust.md`](../../../.github/conventions/rust.md) (a plain noun, without a `Component` or `Resource` suffix):

```rust
use fresnel_ecs::{Component, Resource};

struct Position(Vec3);
impl Component for Position {}

struct Time {
    tick: u64,
}
impl Resource for Time {}
```

An entity holds at most one value of each component type, and a world at most one value of each resource type.

Each component and resource type also says whether the snapshots of a world capture it, through the `SNAPSHOT` constant of its trait (see section 8), and whether the binary and the text formats hold it, through its `SERIALISE` constant (see section 9).

## 2. Spawn and despawn entities

All the state lives in a `World`. An entity is spawned with a bundle: one component, or a tuple of up to 8 bundles, which may nest. A bundle holds each component type at most once:

```rust
let mut world = World::new();
let player = world.spawn((Position(Vec3::ZERO), Velocity(Vec3::X), Player));
let marker = world.spawn(());
world.despawn(marker);
```

An `Entity` is a handle: an index and a generation. Once its entity is despawned, the handle stays harmless, even after a new entity reuses the index: `contains` and `despawn` return `false`, `get`, `get_mut` and `remove` return `None`, and `insert` panics. Handles are only meaningful for the world that made them.

## 3. Add, remove and read components

| Method                 | Use                                                                 |
|------------------------|---------------------------------------------------------------------|
| `insert(entity, c)`    | Adds `c`, or replaces the component of the same type and returns it |
| `remove::<C>(entity)`  | Removes the `C` of the entity and returns it                        |
| `get::<C>(entity)`     | Reads the `C` of the entity                                         |
| `get_mut::<C>(entity)` | Writes the `C` of the entity                                        |

`insert` panics if the entity is not alive; the other methods return `None`.

If the drop of a component panics while its entity is despawned, the entity is despawned and its other components are dropped all the same, then the panic goes on: the world stays consistent.

The entities that have the same set of components share an archetype, which stores each component in its own contiguous array. Adding or removing a component moves the entity to another archetype: each of its components is moved once. This is cheap for one entity, but not meant to happen to many entities every tick: a state that changes often is a field of a component, not the presence of a component.

## 4. Query entities

A query visits every entity that has all the components it names, and gives what it reads and writes. Its terms are `&T` to read a component, `&mut T` to write one, and `Entity` to know which entity is visited, alone or in a tuple of up to 8 terms:

```rust
for (position, velocity) in world.query::<(&mut Position, &Velocity)>() {
    position.0 += velocity.0;
}
```

- A query names each component and `Entity` at most once, or it panics.
- Entities are visited archetype by archetype, each archetype in a linear pass over its arrays. Their order is not specified.
- A query borrows the world mutably: no entity can be spawned, despawned or changed by another path while it runs.

## 5. Use resources

| Method                   | Use                                                              |
|--------------------------|------------------------------------------------------------------|
| `insert_resource(r)`     | Inserts `r`, or replaces the resource of its type and returns it |
| `remove_resource::<R>()` | Removes the `R` and returns it                                   |
| `resource::<R>()`        | Reads the `R`                                                    |
| `resource_mut::<R>()`    | Writes the `R`                                                   |

## 6. Write systems

A system is a function named after what it does, starting with a verb (see [`rust.md`](../../../.github/conventions/rust.md)). Its parameters declare what it reads and writes, from 1 to 8 of them:

| Parameter   | Use                                                                           |
|-------------|-------------------------------------------------------------------------------|
| `Query<Q>`  | Iterates over the entities of the query `Q`, with the terms of section 4      |
| `Res<R>`    | Reads the resource `R`                                                        |
| `ResMut<R>` | Writes the resource `R`                                                       |
| `Jobs`      | The job system the schedule runs on, to spread the work of the system over it |

```rust
fn apply_gravity(mut query: Query<&mut Velocity>, gravity: Res<Gravity>) {
    for velocity in &mut query {
        velocity.0.z -= gravity.0 * TICK_DURATION.as_secs_f32();
    }
}
```

- `Jobs` reads and writes nothing of the world, so it never conflicts: a system that has a lot of work, such as the particles of every emitter, opens a scope on it and spawns its jobs there (see [`jobs.md`](jobs.md)). The thread that waits for the scope runs other jobs meanwhile, the other systems included.

  ```rust
  fn age_sparks(mut sparks: Query<&mut Spark>, jobs: Jobs) {
      jobs.scope(|s| {
          for spark in &mut sparks {
              s.spawn(move || spark.age += 1.0);
          }
      });
  }
  ```

- A system cannot read and write the same component or resource, nor write one twice, through two of its parameters: adding it to a schedule panics.
- A system panics when it runs if the world does not hold a resource it needs.
- A system that spawns or despawns entities, adds or removes components, or inserts or removes resources is exclusive: it takes `&mut World` and nothing else.

```rust
fn spawn_wave(world: &mut World) {
    world.spawn((Position(Vec3::ZERO), Velocity(Vec3::X)));
}
```

## 7. Run systems with schedules

A `Schedule` holds systems, in the order they are added, and runs each of them once per call to `run`, on a world and the job system (see [`jobs.md`](jobs.md)):

```rust
let mut tick = Schedule::new();
tick.add_system(apply_gravity)
    .add_system(apply_velocity)
    .add_system(spawn_wave);
tick.run(&mut world, &jobs);
```

- Two systems conflict when one of them writes a component or a resource that the other reads or writes. Systems that conflict run in the order they were added.
- The other systems run in parallel, each on its own job: a system starts as soon as the systems it conflicts with and that were added before it are done.
- An exclusive system runs alone: the systems added before it are done when it starts, and the systems added after it wait for it.
- Unless a system panics, the result of a run therefore never depends on which systems happen to run at the same time.
- If a system panics, the systems that wait for it, directly or not, do not run, nor does any system from the next exclusive one on; the others still do. `run` then resumes the panic, or one of them if several systems panicked. The schedule can run again.

A game has two schedules:

| Schedule | Runs                                                      | Holds                                                                                   |
|----------|-----------------------------------------------------------|-----------------------------------------------------------------------------------------|
| Tick     | Once per fixed tick, `TICK_RATE_HZ` (60) times per second | The simulation: gameplay, physics, networking. Each tick advances it by `TICK_DURATION` |
| Frame    | Once per frame, whatever the rate of the screen           | The presentation: animation, particles, camera, what rendering reads                    |

The game loop runs the tick schedule as many times as the elapsed time requires, then the frame schedule once (see [`engine.md`](engine.md)).

## 8. Snapshot and restore the world

A `Snapshot` captures the state of a world, which the world can be restored to later: the networking restores a past tick to replay the ticks since, and checks hits against a past state.

### Choose what snapshots capture

Each component and resource type sets the `SNAPSHOT` constant of its trait:

| Value                 | Snapshots                                              | Fits                                                                          |
|-----------------------|--------------------------------------------------------|-------------------------------------------------------------------------------|
| `SnapshotMode::NONE`  | Leave the type out. It is the default                  | The presentation, updated by the frame schedule: animation, particles, camera |
| `SnapshotMode::CLONE` | Capture the type with `Clone`, which it must implement | The simulation, updated by the tick schedule                                  |

```rust
use fresnel_ecs::{Component, SnapshotMode};

#[derive(Clone)]
struct Position(Vec3);
impl Component for Position {
    const SNAPSHOT: SnapshotMode<Self> = SnapshotMode::CLONE;
}

struct Sparkle {
    age: f32,
}
impl Component for Sparkle {}
```

The state of the simulation, everything the tick schedule reads and writes, uses `SnapshotMode::CLONE`: what a snapshot leaves out is not rolled back, so a replayed tick would not give the same result.

### Capture and restore

| Method                | Use                                                                |
|-----------------------|--------------------------------------------------------------------|
| `snapshot()`          | Captures the state of the world in a new `Snapshot`                |
| `snapshot_to(&mut s)` | Captures it in `s`, replacing what `s` held and reusing its memory |
| `restore(&s)`         | Gives the world back the state `s` captured                        |

```rust
let mut history: Vec<Snapshot> = (0..HISTORY_TICKS).map(|_| Snapshot::new()).collect();
world.snapshot_to(&mut history[tick % HISTORY_TICKS]);
// Later, to replay from `past`:
world.restore(&history[past % HISTORY_TICKS]);
```

A snapshot holds no tick number: the code that takes snapshots keeps the tick of each of them, and as many as it needs. Capturing every tick into the same snapshots allocates only when the world grows.

Restoring a snapshot gives back:

- **the entities**: those of the snapshot, with the same handles. The entities spawned since are despawned, and the entities despawned since come back. The entities spawned next get the same handles as after the capture, so a replayed tick spawns the same handles as the first time;
- **the components and resources that snapshots capture**: those of the snapshot, with its values. A component added since is removed, a component removed since comes back, and likewise for the resources;
- **nothing else**: the components that snapshots leave out stay, with their current values, on the entities alive both now and in the snapshot; the entities that come back do not have any. The resources that snapshots leave out stay as they are.

A snapshot is only restored on the world that captured it, or `restore` panics. If the clone of a value panics while capturing, the panic goes on and the snapshot cannot be restored until it captures again. If the clone or the drop of a value panics while restoring, the world is left without any entity, so that it stays consistent, then the panic goes on; the resources that snapshots capture may be restored or not.

### What it costs

- **Capturing** copies each column that snapshots capture, archetype by archetype, in one pass: a `memcpy` for a `Copy` type. The columns of the components left out are not read.
- **Restoring** copies the columns back the same way in each archetype whose entities did not change since the capture: the usual case over the few ticks networking rolls back. In the other archetypes, the ones where an entity was spawned, despawned, or got or lost a component, the entities are rebuilt one by one, each component costing a dynamic call.

## 9. Serialise the world

The state of a world is written to and read from two formats:

| Format | Methods                                                                  | Fits                                                                                             |
|--------|--------------------------------------------------------------------------|--------------------------------------------------------------------------------------------------|
| Binary | `to_binary()`, `write_binary(&mut bytes)`, `read_binary(&bytes, &types)` | The network and the saves: compact, written with [`postcard`](https://crates.io/crates/postcard) |
| Text   | `to_text()`, `to_text_filtered(keep)`, `read_text(&text, &types)`        | The scenes: easy to read and to compare in Git, written in [RON](https://github.com/ron-rs/ron)  |

`write_binary` replaces what `bytes` held and reuses its memory, as `snapshot_to` does. `to_text_filtered` writes what `to_text` does, but with only the entities for which `keep` returns `true`: a reference to an entity left out is written as `None`. The scenes use it to leave out the entities of their groups (see [`scene.md`](scene.md)).

### Choose what the formats hold

A state holds every living entity, with its components whose type is serialised, and the resources whose type is serialised. Each component and resource type sets the `SERIALISE` constant of its trait:

| Value                          | The formats                                                                                                  |
|--------------------------------|--------------------------------------------------------------------------------------------------------------|
| `SerialiseMode::NONE`          | Leave the type out. It is the default                                                                        |
| `SerialiseMode::serde("name")` | Hold the type under `name`, through its implementations of `Serialize` and `Deserialize`, which it must have |

```rust
use fresnel_ecs::{Component, SerialiseMode, SnapshotMode};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
struct Position(Vec3);
impl Component for Position {
    const SNAPSHOT: SnapshotMode<Self> = SnapshotMode::CLONE;
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("position");
}
```

- The name is what the formats write instead of the Rust path of the type: it stays the same when the type is renamed or moved, so that the saves and the scenes written before can still be read. Changing it breaks them.
- A world holds at most one component type and one resource type under each name: spawning or inserting a second type under a name taken panics.
- What the formats hold and what snapshots capture are set apart: a scene holds what an entity looks like, which the rollback does not need.
- The vectors and positions of `fresnel_math` (`Vec2`, `Vec3`, `WorldPos` and `ScreenPos`) implement `Serialize` and `Deserialize`: a serialised type can hold them.
- A `Handle` of `fresnel_assets` implements them too: it is written as the path of its asset, within `Assets::writing`, and read back as the handle of that path, within `Assets::reading` (see [`assets.md`](assets.md)).
- The binary format does not describe itself: a serialised type must not rely on a format that does, as `#[serde(untagged)]`, `#[serde(flatten)]` or `skip_serializing_if` do.

### Write and read

Reading needs a `TypeRegistry`, which finds each type by its name. A game makes one, with every type it serialises, and reads each state with it:

```rust
let mut types = TypeRegistry::new();
types
    .register_component::<Position>()
    .register_component::<Target>()
    .register_resource::<Time>();

let bytes = world.to_binary()?;
let mut copy = World::new();
copy.read_binary(&bytes, &types)?;
```

Reading adds the state to the world, which may already hold entities, and returns the handles of the entities added, in the order of their indices in the state:

- **the entities** of the state are spawned, with their components. Read into a new world, which never held an entity, a state whose entities had the indices `0` to `n - 1` gives them the same indices;
- **the resources** of the state replace the resources of the same type, if any;
- **the references between entities**, through `Entity` values in components or resources, name the new entities. A reference to an entity that was not alive when the state was written gives a handle that is never alive.

An `Entity` is only written or read as part of the state of a world: serialising one on its own fails.

If the data is wrong (an unknown name, a value of the wrong type, a reference to an entity the state does not hold, a truncated binary), reading returns a `SerialiseError` and leaves the world as it was. For the text format, its message gives the line and the column of the mistake.

### The text format

The text lists the resources sorted by name, then the entities sorted by index, each with its components sorted by name, with the same line ends on every system:

```ron
(
    resources: {
        "time": (
            tick: 42,
        ),
    },
    entities: {
        0: {
            "position": (
                x: 1.0,
                y: 2.0,
            ),
            "target": (Some(2)),
        },
        2: {
            "position": (
                x: 3.0,
                y: 0.5,
            ),
        },
    },
)
```

An entity is named by its index in the world that wrote it, and a reference by the index of the entity it names, or `None`.

### What it costs

- **Writing the binary format** writes each column of each archetype in one pass; the names of the types are written once.
- **Reading** stages the values apart from the world, then moves each staged table to its archetype at once. The text format is read twice: once to know every entity, then once to read the values.
- Each value goes through a dynamic call, since the world does not know the types it holds: the formats are not meant to be written every tick.

## 10. See the systems in Tracy

When profiling is enabled (see [`profile.md`](profile.md)), each run of a schedule shows up as a `schedule` zone, and each system as a zone named after its function, on the thread that ran it. When the logs run at the `Debug` level (see [`log.md`](log.md)), a schedule logs its plan at its first run after a system was added: the number of systems, of exclusive systems and of dependencies between the others.

The example of the crate runs a small simulation for 3 seconds, one tick at a time, with systems running in parallel, profiled and logged:

```
cargo run -p fresnel_ecs --example tick --features fresnel_profile/tracy
```

Its log file is written to the `fresnel_ecs_example` folder of the temporary folder of the system.

## 11. Test the ECS

The systems that run at the same time share the world, and borrow from it the columns and the resources they write: this needs `unsafe` code, isolated in the `raw` module of the crate and tested under [Miri](https://github.com/rust-lang/miri) as [`rust.md`](../../../.github/conventions/rust.md) requires. After a change to the crate, run its tests, then run them under Miri too:

```
cargo test -p fresnel_ecs
rustup toolchain install nightly --component miri,rust-src
cargo +nightly miri test -p fresnel_ecs
```

The tests include a test that applies random changes to a world and checks it against a plain model after each one, another that also captures and restores snapshots at random, and another that writes and reads the world in both formats at random: a change to the storage, to the snapshots or to the formats keeps them passing.

After a change to how a schedule runs its systems, also run its tests over several Miri seeds, as described in [`jobs.md`](jobs.md):

```
MIRIFLAGS="-Zmiri-many-seeds=0..16" cargo +nightly miri test -p fresnel_ecs --test schedule
```
