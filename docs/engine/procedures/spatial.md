# Spatial procedure

This document describes how the engine finds the entities near a point or inside an area of the world, through the `fresnel_spatial` crate (see [`overview.md`](../design/overview.md)). It covers the `Position` of the entities, querying the spatial index, when the index is up to date, choosing the size of its cells, how it works and what it costs, and how to benchmark and test the crate.

## 1. Give entities a position

The `Position` component is the position of an entity in the simulation, in world space. It is defined in `fresnel_spatial`, so that the crates of the simulation, such as `fresnel_physics`, can use it without depending on `fresnel_engine`, which re-exports it in its prelude. How the game loop draws it between two ticks is described in [`engine.md`](engine.md).

The index finds the entities that have a `Position`, and only them. The renderer finds the sprites in view through it, so an entity whose sprite is drawn has a `Position` (see [`render.md`](render.md)).

## 2. Query the index

The engine keeps a `SpatialIndex` resource in the world. A system reads it, and gets the entities it finds:

```rust
fn hit_around(mut players: Query<(&Position, &Player)>, index: Res<SpatialIndex>) {
    for (position, _) in &mut players {
        for entity in index.near(position.current.0.truncate(), MELEE_REACH_TILES) {
            // `entity` is at most `MELEE_REACH_TILES` away from the player, the player included.
        }
    }
}
```

| Query                    | Finds the entities                                                         |
|--------------------------|----------------------------------------------------------------------------|
| `near(point, distance)`  | At most `distance` tiles away from `point`. A negative distance finds none |
| `within(area)`           | Inside `area`, a `GroundRect`, its edges included                          |

- Both look at the ground plane only, `x` and `y`: the height `z` is left to the caller, which reads the `Position` of the entities found when it needs it.
- They return an iterator, which allocates nothing: collect it into a buffer the system keeps when it needs the entities more than once.
- The entities come in no particular order.
- `GroundRect::new` takes two opposite corners, in any order.

Outside of a system, the index is read with `world.resource::<SpatialIndex>()`.

## 3. When the index is up to date

The index holds the positions of its last rebuild. The engine rebuilds it with the `index_positions` system, the first of the tick schedule and of the frame schedule:

- each tick and each frame find the entities where the previous schedule left them;
- an entity spawned, moved or despawned during a schedule is found where it is from the start of the next one;
- a system that despawns entities may still meet them in the index until then: `world.contains(entity)` tells whether one is still alive.

Snapshots do not capture the index: it is rebuilt from the positions they capture, at the start of the next schedule (see [`ecs.md`](ecs.md)).

A tool that runs schedules of its own, outside of `fresnel_engine`, inserts a `SpatialIndex` in the world and adds `index_positions` first to each of them.

## 4. Choose the size of the cells

The index cuts the ground plane into square cells, `spatial.cell_size` tiles wide in the `AppConfig` of the game, `DEFAULT_CELL_SIZE` (4 tiles) by default. A cell about as wide as the usual distance of the `near` queries is the fastest: smaller cells make each query visit more of them, larger ones make it look at more entities that are too far. Measure before changing it (see section 6). The physics builds its own index with the same cells, and looks at the bodies larger than half a cell apart from it (see [`physics.md`](physics.md)).

## 5. How it works, and what it costs

The index is a spatial hash. Each cell is hashed into one of a number of buckets, one per entity rounded up to a power of two, so the index stays small whatever the size of the world, and needs no bounds. A rebuild sorts the entities by bucket, in one linear pass, into contiguous arrays; a query visits the bucket of each cell it covers and skips the entities of the other cells that share it. When a query covers at least as many cells as there are buckets, it goes through every entity once instead.

The rebuild starts again from the positions each time, rather than following each change: the ECS does not report which entities moved, and the rebuild costs one linear pass. It allocates only when the world holds more entities than at any rebuild before.

Measured on a desktop CPU, with one entity per 4 square tiles, 64 queries each time:

| Entities | Rebuild  | 64 `near`, 3 tiles: index | Scan    | 64 `within`, 24×24 tiles: index | Scan    |
|----------|----------|---------------------------|---------|---------------------------------|---------|
| 1,000    | 10 µs    | 5.9 µs                    | 88 µs   | 90 µs                           | 281 µs  |
| 10,000   | 122 µs   | 6.7 µs                    | 867 µs  | 137 µs                          | 2.5 ms  |
| 100,000  | 1.9 ms   | 8.2 µs                    | 9.1 ms  | 177 µs                          | 24 ms   |

The scan goes through every entity of the world with a query of the ECS. The cost of the index grows with the number of entities it finds, the scan with the number of entities in the world.

The index is rebuilt at the start of each tick and of each frame, so about twice per frame at 60 frames per second: about 0.25 ms per frame with 10,000 entities, and 4 ms with 100,000.

## 6. Benchmark the index

```
cargo bench -p fresnel_spatial
```

The benchmarks measure the rebuild and both queries against a scan of every entity, for worlds of 1,000, 10,000 and 100,000 entities, with [`criterion`](https://crates.io/crates/criterion). A change to the index shows their numbers before and after, as [`rust.md`](../../../.github/conventions/rust.md) requires.

## 7. Test the crate

```
cargo test -p fresnel_spatial
```

The tests compare the queries with a scan of every entity, over many random points and areas, and check the height, the edges of the shapes, a negative distance, an empty index, entities far beyond any world, and that `index_positions` follows the entities spawned, moved and despawned. They also check the interpolation, the snapshot and the formats of `Position`.
