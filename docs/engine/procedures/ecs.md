# ECS procedure

This document describes how to use the Entity Component System of the engine, through the `fresnel_ecs` crate (see [`overview.md`](../design/overview.md)). It covers declaring components and resources, spawning and despawning entities, adding and removing components, querying them, and what each of these costs, then running systems one tick at a time with schedules, seeing them in Tracy and testing the crate.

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

```rust
fn apply_gravity(mut query: Query<&mut Velocity>, gravity: Res<Gravity>) {
    for velocity in &mut query {
        velocity.0.z -= gravity.0 * TICK_DURATION.as_secs_f32();
    }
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

The game loop runs the tick schedule as many times as the elapsed time requires, then the frame schedule once.

## 8. See the systems in Tracy

When profiling is enabled (see [`profile.md`](profile.md)), each run of a schedule shows up as a `schedule` zone, and each system as a zone named after its function, on the thread that ran it. When the logs run at the `Debug` level (see [`log.md`](log.md)), a schedule logs its plan at its first run after a system was added: the number of systems, of exclusive systems and of dependencies between the others.

The example of the crate runs a small simulation for 3 seconds, one tick at a time, with systems running in parallel, profiled and logged:

```
cargo run -p fresnel_ecs --example tick --features fresnel_profile/tracy
```

Its log file is written to the `fresnel_ecs_example` folder of the temporary folder of the system.

## 9. Test the ECS

The systems that run at the same time share the world, and borrow from it the columns and the resources they write: this needs `unsafe` code, isolated in the `raw` module of the crate and tested under [Miri](https://github.com/rust-lang/miri) as [`rust.md`](../../../.github/conventions/rust.md) requires. After a change to the crate, run its tests, then run them under Miri too:

```
cargo test -p fresnel_ecs
rustup toolchain install nightly --component miri,rust-src
cargo +nightly miri test -p fresnel_ecs
```

The tests include a test that applies random changes to a world and checks it against a plain model after each one: a change to the storage keeps it passing.

After a change to how a schedule runs its systems, also run its tests over several Miri seeds, as described in [`jobs.md`](jobs.md):

```
MIRIFLAGS="-Zmiri-many-seeds=0..16" cargo +nightly miri test -p fresnel_ecs --test schedule
```
