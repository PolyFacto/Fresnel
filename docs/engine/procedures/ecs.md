# ECS procedure

This document describes how to use the Entity Component System of the engine, through the `fresnel_ecs` crate (see [`overview.md`](../design/overview.md)). It covers declaring components and resources, spawning and despawning entities, adding and removing components, querying them, and what each of these costs.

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

## 6. Test the ECS

The crate holds no `unsafe` code: its tests run with `cargo test -p fresnel_ecs`. They include a test that applies random changes to a world and checks it against a plain model after each one: a change to the storage keeps it passing.
