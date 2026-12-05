# Physics procedure

This document describes how the engine stops the entities from going through each other, through the `fresnel_physics` crate (see [`overview.md`](../design/overview.md)). It covers giving entities a shape, moving them, how they collide, detecting what enters an area with sensors, when the physics runs, replaying a tick, writing the components in scenes, how it works and what it costs, and how to benchmark and test the crate.

## 1. Give entities a shape

The `Collider` component gives an entity a `Shape` on the ground plane, centred on its `Position` (see [`spatial.md`](spatial.md)). An entity that has both is a body:

```rust
setup.world.spawn((Position::new(WorldPos::new(4.0, 0.0, 0.0)), Collider::new(Shape::rect(Vec2::new(1.0, 6.0)))));
setup.world.spawn((Player, Position::new(WorldPos::ZERO), Collider::new(Shape::circle(0.3)), Velocity::default()));
```

| Shape               | Is                                                       | Fits                       |
|---------------------|----------------------------------------------------------|----------------------------|
| `Shape::circle(r)`  | A circle of radius `r` tiles                             | Characters, barrels, trees |
| `Shape::rect(size)` | A rectangle of `size` tiles, its sides along `x` and `y` | Walls, crates, tiles       |

- A body without a `Velocity` is static: the physics never moves it. A body with one moves (see section 2).
- `Shape::rect(Vec2::ONE)` covers one tile. Its variant holds half its size: `Shape::Rect { half_size }`.
- A negative or NaN size counts as `0.0`.
- The shapes look at the ground plane only, `x` and `y`: the height `z` of the positions is left as it is.

## 2. Move bodies

The `Velocity` component moves an entity, in tiles per second on the ground plane. The game sets it, for example from the actions of the player, and the physics moves the `Position` by it at the end of the tick:

```rust
fn move_player(mut players: Query<(&mut Velocity, &Player)>, actions: Res<Actions>, controls: Res<Controls>) {
    let direction = actions.tick().axis_2d(controls.movement);
    for (velocity, _) in &mut players {
        velocity.0 = direction * PLAYER_SPEED_TILES_PER_S;
    }
}
```

- The physics never changes the velocity: a body stopped by a wall keeps it, and moves again once the wall is gone.
- An entity with a velocity but without a `Collider` moves freely, through everything.
- A system that moves `position.current` itself, or calls `position.teleport`, places the entity without collisions. A moving body left overlapping other bodies is pushed out of them at the end of the tick (see section 3).

## 3. How bodies collide

Each tick, each moving body goes by its velocity until it meets another body, then slides along it, like the character controllers of most engines:

- it stops against static and moving bodies alike, and never pushes them;
- it slides along what it meets, keeping its speed along the surface, and goes round a round body;
- in a corner between two bodies, it stops;
- however fast it goes, it never goes through a body: its whole way is tested, not only where it ends;
- it stops `0.001` tiles before what it meets, along its way: a gap that keeps its next move from starting inside it;
- a moving body that starts the tick overlapping other bodies is first pushed out of them, by the shortest way. Static bodies may overlap each other.

The moving bodies move one after the other, in the order of their `Entity`: a body that moves later sees where the earlier ones ended.

## 4. Detect what enters an area

The `Sensor` component is an area, centred on the position of its entity, that finds the bodies inside it without stopping them: a trap, a door that opens, a zone that starts a dialogue.

```rust
setup.world.spawn((Position::new(WorldPos::new(8.0, 2.0, 0.0)), Sensor::new(Shape::circle(1.5)), Trap));

fn spring_traps(mut traps: Query<(&Sensor, &Trap)>) {
    for (sensor, _) in &mut traps {
        for &entity in sensor.entered() {
            // `entity` entered the trap at the last tick.
        }
    }
}
```

| Method      | Gives the bodies                                                                                            |
|-------------|-------------------------------------------------------------------------------------------------------------|
| `inside()`  | Whose shape overlaps the area, at the last tick                                                             |
| `entered()` | That are inside, and were not at the tick before                                                            |
| `left()`    | That were inside at the tick before, and are not: moved out, despawned, or without a collider or a position |

- They give the entities sorted, and only those that have a `Collider` and a `Position`, the entity of the sensor left out.
- The sensor has its own shape: an entity can be a body and a sensor at once, such as a character that picks up what comes near it.
- A body that only touches the edge of the area is not inside it.
- A sensor with a `Velocity` moves like any entity: freely without a `Collider`, as a body with one.

## 5. When the physics runs

The engine runs two systems at the end of the tick schedule, after the systems of the game:

1. `move_bodies` moves the entities that have a `Velocity` and a `Position`;
2. `update_sensors` fills the sensors, from where the bodies ended the tick.

So:

- a velocity a system of the game sets moves the body in the same tick;
- the sensors are read by the systems of the next tick, which see what entered and left at the end of the tick before;
- the `SpatialIndex` of the engine finds the bodies where the physics left them from the start of the next schedule (see [`spatial.md`](spatial.md)).

The two systems keep their state in the `Physics` resource, which the engine inserts in the world. A tool that runs schedules of its own, outside of `fresnel_engine`, inserts a `Physics` in the world and adds `move_bodies` then `update_sensors` to its tick schedule.

## 6. Replay a tick

A tick replayed on the same machine gives the same result, as the networking needs (see [`ecs.md`](ecs.md)): the bodies move in the order of their entities, whatever the order the ECS stores them in.

Snapshots capture `Collider`, `Velocity` and `Sensor`, the entities inside each sensor included. They leave out the `Physics` resource, which holds nothing the next tick needs.

## 7. Write the components in scenes

The formats of the ECS write the components under these names:

| Component  | Name       | In a scene                                                                     |
|------------|------------|--------------------------------------------------------------------------------|
| `Collider` | `collider` | `"collider": Circle(radius: 0.3)` or `"collider": Rect(half_size: (0.5, 3.0))` |
| `Velocity` | `velocity` | `"velocity": ((1.0, 0.0))`, in tiles per second                                |
| `Sensor`   | `sensor`   | `"sensor": (shape: Circle(radius: 1.5))`: it starts with nothing inside        |

A game that writes them in its scenes registers them with the other types of its scenes (see [`scene.md`](scene.md)):

```rust
types.register_component::<Collider>().register_component::<Velocity>().register_component::<Sensor>();
```

## 8. How it works, and what it costs

Inside the crate, every shape is a rectangle grown by a radius on every side: a circle is one of no size, a rectangle one of no radius. Two such shapes touch when the centre of one enters their Minkowski sum, a shape of the same kind, so every pair of shapes is tested by the same code: a distance, to push a body out, and a ray cast, to find where its way first meets another body.

At each tick, `move_bodies` copies the bodies into arrays and rebuilds an index of `fresnel_spatial` with their positions: the `SpatialIndex` of the engine holds the positions of the start of the tick, before the systems of the game moved them. Each moving body then finds the bodies it may meet through the index, around where it starts, by as far as it moves, grown by the size of the largest body and by the farthest a body moved since. As in a loose grid, the few bodies larger than half a cell of the index, such as long walls, are kept out of it and looked at by each moving body near them, and so are the bodies that moved farther than half a cell during the tick: one of them would otherwise make every search cover the world. The cells of the index are those of the `SpatialIndex` of the engine, `spatial.cell_size` in the `AppConfig` of the game (see [`engine.md`](engine.md)).

The arrays and the index are kept from one tick to the next: a tick allocates only when the world holds more bodies than at any tick before.

Measured on a desktop CPU, with one body per 4 square tiles, 4 in 5 of them moving at up to 6 tiles per second, 1 in 100 of them a sensor, and 4 long walls around the world:

| Bodies  | Tick   |
|---------|--------|
| 1,000   | 180 µs |
| 10,000  | 1.4 ms |
| 100,000 | 21 ms  |

Most of the time goes to the searches of the index, one per moving body. Keeping the long walls out of the index matters: with them in it, each search covers the whole world, and a tick of 1,000 bodies takes 28 ms.

## 9. Benchmark the physics

```
cargo bench -p fresnel_physics
```

The benchmark measures one tick of the physics, the bodies then the sensors, in the worlds of section 8, with [`criterion`](https://crates.io/crates/criterion). A change to the physics shows its numbers before and after, as [`rust.md`](../../../.github/conventions/rust.md) requires.

## 10. Test the crate

```
cargo test -p fresnel_physics
```

The tests check the distances and the ray casts of the shapes, rectangles of no thickness included, then the bodies: stopping against a wall, sliding along it and round a circle, stopping in a corner, a fast body against a thin wall, moving bodies stopping each other without pushing, a body pushed out of an overlap, the height and the velocity left as they are, and the bodies added and removed between ticks. In crowds of random bodies, some of them fast, they check that no two bodies ever overlap, and that a tick gives the same result when it is replayed, whatever the size of the cells of the index and the order the ECS stores the bodies in. With bodies spawned overlapping, they check that the size of the cells does not change how they are pushed out either. They also check what the sensors find, their entities in any order after a world is read, and the formats of the components.
