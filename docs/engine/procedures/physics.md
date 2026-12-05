# Physics procedure

This document describes how the engine stops the entities from going through each other, through the `fresnel_physics` crate (see [`overview.md`](../design/overview.md)). It covers giving entities a shape and a height, moving them, how they collide, floors and bridges, gravity and jumps, detecting what enters an area with sensors, when the physics runs, replaying a tick, writing the components in scenes, how it works and what it costs, and how to benchmark and test the crate.

## 1. Give entities a shape

The `Collider` component gives an entity a `Shape` on the ground plane, centred on its `Position` (see [`spatial.md`](spatial.md)), and a height. An entity that has both is a body:

```rust
setup.world.spawn((Position::new(WorldPos::new(4.0, 0.0, 0.0)), Collider::new(Shape::rect(Vec2::new(1.0, 6.0)))));
setup.world.spawn((Player, Position::new(WorldPos::ZERO), Collider::new(Shape::circle(0.3)).with_height(1.8), Velocity::default(), Gravity::default()));
```

| Shape               | Is                                                       | Fits                       |
|---------------------|----------------------------------------------------------|----------------------------|
| `Shape::circle(r)`  | A circle of radius `r` tiles                             | Characters, barrels, trees |
| `Shape::rect(size)` | A rectangle of `size` tiles, its sides along `x` and `y` | Walls, crates, tiles       |

- A body without a `Velocity` or a `Gravity` is static: the physics never moves it. A body with one moves (see sections 2 and 5).
- `Shape::rect(Vec2::ONE)` covers one tile. Its variant holds half its size: `Shape::Rect { half_size }`.
- A negative or NaN size counts as `0.0`.

The body rises `height` tiles from the height `z` of its position: it covers the heights from `z` to `z + height`.

| Collider                              | Covers                            | Fits                                |
|---------------------------------------|-----------------------------------|-------------------------------------|
| `Collider::new(shape)`                | Every height, above and below `z` | Walls, and games with no height     |
| `Collider::new(shape).with_height(h)` | From `z` to `z + h`               | Characters, crates, floors, bridges |

- A negative or NaN height counts as `0.0`. A body of height `0.0` is a floor of no thickness: it is stood on, and walked under, at its `z`.
- Two bodies collide only if the heights they cover overlap by more than `0.001` tiles. Two bodies that only touch, such as a character standing on a floor, do not, and neither do two floors whose tops differ by a rounding error, such as `0.7` and `0.1 + 0.6`.

While the debug drawing is shown, the engine draws the shape of each collider and of each sensor over the sprites, as high as it collides (see [`debug.md`](debug.md)).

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
- The velocity leaves the height as it is: the `Gravity` moves it (see section 5).

## 3. How bodies collide

Each tick, each moving body goes by its velocity until it meets another body whose heights overlap its own, then slides along it, like the character controllers of most engines:

- it stops against static and moving bodies alike, and never pushes them;
- it slides along what it meets, keeping its speed along the surface, and goes round a round body;
- in a corner between two bodies, it stops;
- however fast it goes, it never goes through a body: its whole way is tested, not only where it ends;
- it stops `0.001` tiles before what it meets, along its way: a gap that keeps its next move from starting inside it;
- a moving body that starts the tick overlapping other bodies is first pushed out of them, by the shortest way: on the ground plane, up onto the other body or down under it. It goes up or down only to a height where it overlaps no other body. A character spawned a little inside a floor is thus pushed up onto it, and one caught between a floor and a ceiling too low for it is pushed out on the ground plane, or up onto the ceiling if that is shorter. Static bodies may overlap each other.

The moving bodies move one after the other, in the order of their `Entity`: a body that moves later sees where the earlier ones ended.

## 4. Floors and bridges

A floor is a static body whose top is stood on: a sprite of the floor, and a `Collider` with a height. Each kind of ground is made of such bodies:

```rust
// The ground, its top at the height 0.
setup.world.spawn((Position::new(WorldPos::new(0.0, 0.0, -1.0)), Collider::new(Shape::rect(Vec2::splat(40.0))).with_height(1.0)));
// A platform one tile high, which a character jumps onto, or walks against.
setup.world.spawn((Position::new(WorldPos::new(6.0, 0.0, 0.0)), Collider::new(Shape::rect(Vec2::splat(4.0))).with_height(1.0)));
// A bridge from the height 2 to 2.2: a character walks on it, another under it.
setup.world.spawn((Position::new(WorldPos::new(0.0, 6.0, 2.0)), Collider::new(Shape::rect(Vec2::new(10.0, 2.0))).with_height(0.2)));
```

- There is no ground of its own at `z = 0`: an entity with a `Gravity` stands only on bodies, and falls where there is none, into a hole for example.
- A body stands on a floor as long as its shape overlaps the floor on the ground plane: it falls once it has walked off the edge entirely.
- A body that walks into the side of a higher floor stops against it, as against a wall: it climbs onto it by jumping. Steps and slopes climbed by walking are not handled.
- A body walks under another as long as the heights they cover do not overlap: a character of height `1.8` walks under a bridge whose bottom is at `2`, and one of height `3` stops against it.

## 5. Gravity and jumps

The `Gravity` component pulls an entity down. It holds its vertical speed, `speed`, in tiles per second, positive up. Each tick, after moving the entity by its velocity, the physics:

1. takes the gravity of the `PhysicsConfig` off the speed, `30` tiles per second squared by default;
2. moves the height of the entity by the speed;
3. if the entity has a `Collider`, lands it on the top of the highest body under it that it meets on the way, or stops it under the body over it that it meets, and sets its speed to `0.0` in both cases. A top at most `0.001` tiles above its feet is landed on too.

`on_ground()` tells whether the entity stood on a body at the last tick. `jump(speed)` launches it, only if it is on the ground, and returns whether it did:

```rust
fn jump(mut players: Query<(&mut Gravity, &Player)>, actions: Res<Actions>, controls: Res<Controls>) {
    if actions.tick().just_pressed(controls.jump) {
        for (gravity, _) in &mut players {
            gravity.jump(JUMP_SPEED_TILES_PER_S);
        }
    }
}
```

- A jump at `speed` raises the entity by about `speed² / (2 × gravity)` tiles: `8` tiles per second, about `1` tile with the default gravity.
- A jump leaves the ground at once: a second `jump` before the next tick does nothing.
- However fast it falls, an entity never goes through a floor, even of no thickness: its whole way down is tested.
- An entity with a `Gravity` but without a `Collider` falls through everything, and so does one whose collider covers every height: it needs a height to land.
- An entity with a `Gravity` but without a `Velocity` falls too, such as a crate. A body landing on a moving body stands on it, but does not move with it.
- The game may set `speed` itself, for a spring or a knock up.

The gravity of a game is set in its `AppConfig`, under `physics` (see [`engine.md`](engine.md)):

```rust
let mut config = AppConfig::new("my_game", env!("CARGO_PKG_VERSION"), projection);
config.physics.gravity = 40.0;
```

## 6. Detect what enters an area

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
- As a collider, a sensor covers every height by default, and `Sensor::new(shape).with_height(h)` the heights from its `z` to `z + h`. A body is inside only if the heights they cover overlap: a pressure plate under a bridge, `with_height(0.1)`, finds the character that walks on it, not the one on the bridge.
- A body that only touches the edge of the area is not inside it.
- A sensor with a `Velocity` moves like any entity: freely without a `Collider`, as a body with one.

## 7. When the physics runs

The engine runs two systems at the end of the tick schedule, after the systems of the game:

1. `move_bodies` moves the entities that have a `Position` and a `Velocity` or a `Gravity`;
2. `update_sensors` fills the sensors, from where the bodies ended the tick.

So:

- a velocity, a speed or a jump a system of the game sets moves the body in the same tick;
- `on_ground()` and the sensors are read by the systems of the next tick, which see where the bodies ended the tick before;
- the `SpatialIndex` of the engine finds the bodies where the physics left them from the start of the next schedule (see [`spatial.md`](spatial.md)).

The two systems keep their state in the `Physics` resource, which the engine inserts in the world. A tool that runs schedules of its own, outside of `fresnel_engine`, inserts a `Physics::new(spatial_config, PhysicsConfig::default())` in the world and adds `move_bodies` then `update_sensors` to its tick schedule. `Physics::new` panics if the gravity is not finite.

## 8. Replay a tick

A tick replayed on the same machine gives the same result, as the networking needs (see [`ecs.md`](ecs.md)): the bodies move in the order of their entities, whatever the order the ECS stores them in.

Snapshots capture `Collider`, `Velocity`, `Gravity` and `Sensor`, the entities inside each sensor included. They leave out the `Physics` resource, which holds nothing the next tick needs.

## 9. Write the components in scenes

The formats of the ECS write the components under these names:

| Component  | Name       | In a scene                                                                                                                       |
|------------|------------|----------------------------------------------------------------------------------------------------------------------------------|
| `Collider` | `collider` | `"collider": (shape: Circle(radius: 0.3), height: 1.8)`, or `"collider": (shape: Rect(half_size: (0.5, 3.0)))` for every height  |
| `Velocity` | `velocity` | `"velocity": ((1.0, 0.0))`, in tiles per second                                                                                  |
| `Gravity`  | `gravity`  | `"gravity": ()`, or `"gravity": (speed: 2.0)` in tiles per second: it starts off the ground                                      |
| `Sensor`   | `sensor`   | `"sensor": (shape: Circle(radius: 1.5))` or `"sensor": (shape: Circle(radius: 1.5), height: 0.1)`: it starts with nothing inside |

A game made with `fresnel_engine` writes them in its scenes as they are: the engine registers them (see [`engine.md`](engine.md)). A tool that uses `fresnel_scene` without the engine registers them with the other types of its scenes (see [`scene.md`](scene.md)):

```rust
types.register_component::<Collider>().register_component::<Velocity>().register_component::<Gravity>().register_component::<Sensor>();
```

## 10. How it works, and what it costs

Inside the crate, every shape is a rectangle grown by a radius on every side: a circle is one of no size, a rectangle one of no radius. Two such shapes touch when the centre of one enters their Minkowski sum, a shape of the same kind, so every pair of shapes is tested by the same code: a distance, to push a body out, and a ray cast, to find where its way first meets another body. Along the height, each body covers a span, from its bottom to its top, or every height: two bodies are tested on the ground plane only if their spans overlap.

At each tick, `move_bodies` copies the bodies into an array, where the point, the shape and the span of each body share 32 bytes, and rebuilds an index of `fresnel_spatial` with their points on the ground plane: the `SpatialIndex` of the engine holds the positions of the start of the tick, before the systems of the game moved them. Each moving body then finds the bodies it may meet through the index, around where it starts, by as far as it moves, grown by the size of the largest body and by the farthest a body moved since, and copies them next to each other, at any height. It moves on the ground plane among those whose spans overlap its own, then rises or falls among those under and over the point where it ends. As in a loose grid, the few bodies larger than half a cell of the index, such as long walls and the ground, are kept out of it and looked at by each moving body near them, and so are the bodies that moved farther than half a cell during the tick: one of them would otherwise make every search cover the world. The cells of the index are those of the `SpatialIndex` of the engine, `spatial.cell_size` in the `AppConfig` of the game (see [`engine.md`](engine.md)).

The arrays and the index are kept from one tick to the next: a tick allocates only when the world holds more bodies than at any tick before.

Measured on a desktop CPU, with one body per 4 square tiles, 4 in 5 of them moving at up to 6 tiles per second, 1 in 100 of them a sensor, and 4 long walls around the world. On the ground plane, every body covers every height; with a ground, the bodies are 1.5 tiles high and stand on a ground, gravity pulls the moving ones down, and 1 in 30 of them is in the air:

| Bodies  | Tick, on the ground plane | Tick, with a ground |
|---------|---------------------------|---------------------|
| 1,000   | 215 µs                    | 240 µs              |
| 10,000  | 1.7 ms                    | 1.9 ms              |
| 100,000 | 22 ms                     | 25 ms               |

Most of the time goes to the searches of the index, one per moving body. Keeping the long walls out of the index matters: with them in it, each search covers the whole world, and a tick of 1,000 bodies takes 28 ms.

## 11. Benchmark the physics

```
cargo bench -p fresnel_physics
```

The benchmark measures one tick of the physics, the bodies then the sensors, in the worlds of section 10, with [`criterion`](https://crates.io/crates/criterion): the group `step` on the ground plane, the group `step_ground` with a ground. A change to the physics shows its numbers before and after, as [`rust.md`](../../../.github/conventions/rust.md) requires.

## 12. Test the crate

```
cargo test -p fresnel_physics
```

The tests check the distances and the ray casts of the shapes, rectangles of no thickness included, then the bodies: stopping against a wall, sliding along it and round a circle, stopping in a corner, a fast body against a thin wall, moving bodies stopping each other without pushing, a body pushed out of an overlap, the height and the velocity left as they are without a gravity, and the bodies added and removed between ticks. In crowds of random bodies, some of them fast, they check that no two bodies ever overlap, and that a tick gives the same result when it is replayed, whatever the size of the cells of the index and the order the ECS stores the bodies in. With bodies spawned overlapping, they check that the size of the cells does not change how they are pushed out either.

For the heights, they check falling and landing on floors at several heights, a floor of no thickness included, a fast fall through a thin floor, jumping and landing again, no jump in the air, stopping under a ceiling, also when the game launches the body up at each tick, walking from a floor to another whose top is a rounding error higher, a body caught between a floor and a low ceiling, walking under a bridge and on it, and a body too tall to go under it, falling off the edge of a floor and stopping against its side, jumping onto a higher floor, a body pushed up onto the floor it starts inside, an entity without a collider falling through floors, and a body landing on another. In crowds of characters that jump among platforms and bridges, some of them fast, they check that no two bodies whose heights overlap ever overlap on the ground plane, that the characters stand at several heights, and that a tick gives the same result when it is replayed, their vertical speeds included, whatever the size of the cells of the index.

They also check what the sensors find, at their heights only, their entities in any order after a world is read, and the formats of the components.
