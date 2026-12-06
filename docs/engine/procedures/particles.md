# Particles procedure

This document describes how the engine emits particles, through the `fresnel_particles` crate (see [`overview.md`](../design/overview.md)): many small images, such as sparks, smoke or dust, drawn among the sprites without being entities of their own. It covers adding an emitter to an entity, its settings, writing it in a scene, bursts, when the particles are simulated, how they are drawn, how an emitter follows its entity, how to see them in Tracy, and how to test, measure and see the crate.

## 1. Add an emitter

The `Emitter` component emits particles from a world position. The game loads the image of the particles, and spawns the entity with an emitter of it:

```rust
let spark = assets.load::<Image>("particles/spark.png");
world.spawn((
    Position::new(torch),
    Emitter::new(spark)
        .with_blend(Blend::Additive)
        .with_rate(40.0)
        .with_lifetime(0.4, 0.8)
        .with_velocity(Vec3::new(0.0, 0.0, 3.0), Vec3::new(2.0, 2.0, 1.0))
        .with_acceleration(Vec3::new(0.0, 0.0, -9.8))
        .with_size(24.0, 4.0)
        .with_color([4.0, 2.0, 0.6, 1.0], [2.0, 0.4, 0.1, 0.0]),
));
```

Each frame, the emitter ages its particles, removes those whose life is over, moves and turns the others, then emits new ones. Each particle draws its random values, where it is born, its lifetime, its velocity, its rotation and its spin, between the bounds of the settings; its size and its colour go from their value at birth to their value at death, in proportion to its age. Once born, a particle lives in world space: it no longer follows the emitter, so a moving emitter leaves a trail.

The emitter is part of the presentation, like the sprite: snapshots leave it out (see [`ecs.md`](ecs.md)).

## 2. Its settings

The settings are the public fields of the emitter. `Emitter::new(image)` gives them their defaults, and a `with_` method changes each of them: `with_region`, `with_blend`, `with_rate`, `with_max_particles`, `with_position`, `with_spawn_radius`, `with_lifetime(min, max)`, `with_velocity(velocity, spread)`, `with_acceleration`, `with_drag`, `with_rotation(min, max)`, `with_spin(min, max)`, `with_size(start, end)` and `with_color(start, end)`. A system can change them at any time: they apply to the particles born from then on, except the image, the region, the acceleration, the drag, the size, the colour and the blend, which apply to every particle.

| Field             | Use                                                                                                                                                  | Default            |
|-------------------|------------------------------------------------------------------------------------------------------------------------------------------------------|--------------------|
| `image`           | The `Handle<Image>` each particle draws                                                                                                              |                    |
| `region`          | The part of the image drawn: `None`, the whole image; or `Some(Region)`, a rectangle of it (see [`render.md`](render.md))                             | `None`             |
| `blend`           | `Blend::Alpha`, blended by their opacity, such as smoke; or `Blend::Additive`, added to what is behind them, such as sparks (see section 6)          | `Alpha`            |
| `rate`            | The particles emitted per second. A fraction is carried over to the next frame: `0.5` emits one particle every 2 seconds                             | `10.0`             |
| `max_particles`   | The most particles alive at once: what the rate or a burst would emit beyond it is dropped, and not emitted later                                    | `1000`             |
| `position`        | The world position the particles are born around. The game copies the `Position` of the entity into it (see section 7)                             | The origin         |
| `spawn_radius`    | How far from the position the particles are born, in world units: at a random point of the ball of this radius, every point as likely              | `0.0`              |
| `lifetime`        | The shortest and the longest a particle lives, in seconds, `(min, max)`. `inf` as the longest makes particles that never die                        | `(1.0, 1.0)`       |
| `velocity`        | The velocity of a particle at birth, in world units per second                                                                                       | `(0.0, 0.0, 1.0)`  |
| `velocity_spread` | How much the velocity at birth varies along each axis: each particle adds a random value between `-spread` and `+spread`                             | Zero               |
| `acceleration`    | The acceleration of every particle, in world units per second squared: gravity, `(0.0, 0.0, -9.8)`, a wind, smoke rising                            | Zero               |
| `drag`            | How fast the air slows the particles, per second: `1.0` keeps about 37% of the velocity after a second. Under an acceleration, they tend to the speed `acceleration / drag` | `0.0` |
| `rotation`        | The range of the rotation of a particle at birth, in radians, clockwise on the screen, `(min, max)`                                                  | `(0.0, 0.0)`       |
| `spin`            | The range of the speed of rotation of a particle, in radians per second, `(min, max)`                                                                | `(0.0, 0.0)`       |
| `size`            | The size of the larger side of the image of a particle, at birth and at death, in reference pixels, `(start, end)`                                   | `(32.0, 32.0)`     |
| `color`           | The colour the image is multiplied by, in linear values, then the opacity, at birth and at death, `(start, end)`. Above `1.0`, brighter than the image; an opacity going to `0.0` fades the particles out | White, opaque |

The motion of the particles is the closed form of a constant acceleration with a drag proportional to the velocity, over the time of each frame: the particles follow the same path whatever the frame rate.

`len()` gives the number of live particles, `is_empty()` whether there is none, and `capacity()` the number the emitter holds memory for. The particles of an emitter are stored as a Structure of Arrays, which grows to the most particles the emitter held at once and is then reused: a running emitter does not allocate. `with_seed(seed)` makes an emitter draw its random values from `seed`, so that two emitters of the same settings and seed emit the same particles, in a test for example; otherwise, the random values of each emitter differ from those of every other.

A value out of its range, set by the game, is read by the simulation as the nearest harmless one: a rate, a spawn radius or a drag that is negative or not finite as zero, a vector, a rotation or a spin that is not finite as zero, a size or a channel of colour that is negative or not finite as zero. An emitter whose lifetime is not greater than zero, or whose position is not finite, emits nothing.

## 3. In a scene

A scene and a save hold the emitter under the name `emitter` (see [`scene.md`](scene.md)). Its image is written as the path of its file, relative to the root folder of the assets (see [`assets.md`](assets.md)):

```ron
"position": (4.0, 2.0, 1.0),
"emitter": (
    image: "particles/spark.png",
    blend: Additive,
    rate: 40.0,
    lifetime: (0.4, 0.8),
    velocity: (0.0, 0.0, 3.0),
    velocity_spread: (2.0, 2.0, 1.0),
    acceleration: (0.0, 0.0, -9.8),
    size: (24.0, 4.0),
    color: ((4.0, 2.0, 0.6, 1.0), (2.0, 0.4, 0.1, 0.0)),
),
```

- Only the `image` is needed: the settings left out take the values of the table of section 2.
- A `region` is written `Some((x: 0, y: 0, width: 16, height: 16))`, a `blend` `Alpha` or `Additive`, a vector `(x, y, z)`, and a colour `(red, green, blue, opacity)`.
- The formats hold the settings, and not the particles: an emitter read starts without particles, and emits from its next frame.
- A value out of its range fails to read the scene, with an error that names it and gives its line: a number that is not finite, a negative rate, spawn radius, drag, size or colour, or a lifetime that is not greater than zero or whose first bound is greater than its second.

## 4. Bursts

`burst(count)` emits `count` particles at the next simulation, on top of those of the rate, such as the sparks of a hit. An emitter that only bursts has a `rate` of `0.0`:

```rust
fn spark_hits(mut hits: Query<(&mut Emitter, &Hit)>) {
    for (emitter, hit) in &mut hits {
        if hit.this_frame {
            emitter.burst(30);
        }
    }
}
```

Bursts asked for before the same simulation add up. The particles beyond `max_particles` are dropped.

## 5. When the particles are simulated

The particles are simulated by a system of the frame schedule, after the systems of the game, by the time of the frame (see [`ecs.md`](ecs.md)): a burst or a setting changed by a system of the frame schedule shows in the same frame; one changed by a tick, in the frame that follows it. The app of `fresnel_engine` does not run this system yet: the game adds it to its frame schedule, as shown below. The particles are written to the `Particles` resource of `fresnel_render`, which the renderer draws.

The simulation runs on the job system (see [`jobs.md`](jobs.md)), through the `Jobs` parameter of its system (see [`ecs.md`](ecs.md)):

1. each emitter ages, moves and removes its particles, then emits new ones, on a job of its own; an emitter of many particles splits them into jobs of 16,384 particles;
2. `Particles` is cleared, then given one group per emitter that has live particles, at the position of the emitter: an emitter without particles gives none;
3. each emitter writes its particles to its group, on jobs as in step 1, from the back to the front for the particles blended by their opacity.

When all the emitters hold fewer particles than one job is worth, they are simulated on the thread of the system, without waking the workers.

The game inserts the `Particles` resource, and adds a system to its frame schedule that calls `simulate_particles` with the emitters, the particles, the job system, the projection of the game and the time of the frame, here the `Time` of `fresnel_engine` (see [`engine.md`](engine.md)):

```rust
world.insert_resource(Particles::new());
app.add_frame_system(
    move |mut emitters: Query<&mut Emitter>, mut particles: ResMut<Particles>, jobs: Jobs, time: Res<Time>| {
        simulate_particles(&mut emitters, &mut particles, &jobs, &projection, time.delta());
    },
);
```

`simulate_particles` also takes a slice of emitters, `&mut [Emitter]`, outside of a world.

## 6. How the particles are drawn

Each particle is a small image facing the camera, centred on its position, turned by its rotation, of its size, multiplied by its colour. The particles are not lit: their colour is the one they are drawn with, and can go above `1.0` for particles that glow, since the frame is drawn in HDR (see [`render.md`](render.md)).

| Blend      | Fits                     | Drawn                                                                                                  |
|------------|--------------------------|--------------------------------------------------------------------------------------------------------|
| `Alpha`    | Smoke, dust, leaves      | Blended by their opacity: each hides what is behind it as much as it is opaque. Sorted from the back to the front, by `IsoProjection::depth` |
| `Additive` | Sparks, fire, magic      | Added to what is behind them, weighed by their opacity: the more overlap, the brighter, whatever their order. Not sorted |

Each emitter is a group of particles, which the renderer sorts among the semi-transparent pixels of the sprites by the depth of the position of the emitter (see [`render.md`](render.md)).

## 7. Move an emitter

`position` is what the emitter emits from: like the placement of a sprite, it is part of the presentation, written once per frame. The simulation keeps its own position, the `Position` of the entity (see [`spatial.md`](spatial.md)), which the game copies into the emitter each frame, before the particles are simulated, where the frame draws it, `position.interpolate(time.alpha())` (see [`engine.md`](engine.md)): a torch carried by a character then emits from where the character is drawn. The game loop of `fresnel_engine` does not copy it yet, as it does for the sprites.

## 8. See the particles in Tracy

When profiling is enabled (see [`profile.md`](profile.md)), each frame shows a `simulate particles` zone, with an `update emitter` zone per emitter, for its aging, motion and emission, and a `write particles` zone per emitter with particles, for its sorting and writing, on the threads that ran them.

## 9. Test and measure the crate

```
cargo test -p fresnel_particles
```

The tests need no window and no GPU. They check the emission at a rate with its fractions carried over, bursts, the cap, the particles dying at the end of their lifetime and their random lifetimes within bounds, the motion under a velocity, an acceleration and a drag against its closed form at several frame rates, the size, the colour and the rotation over a life, the spawn radius, the groups of the emitters with particles only, the particles blended by their opacity listed from the back to the front, a running emitter that does not grow its memory, the random values of the emitters, the values out of range, and a system in a schedule that gives the same particles on one thread and on several. Others write the emitters to the formats of the ECS and read them back, with their image as a path, the defaults of the settings left out, and the values out of range refused.

```
cargo bench -p fresnel_particles
```

The benchmark measures one frame of the simulation, at 60 frames per second, with [`criterion`](https://crates.io/crates/criterion): 10,000, 100,000 and 1,000,000 particles spread over 4 full emitters, half of them sparks added to the frame, half of them smoke sorted from the back to the front, in the group `simulate_one_thread` on the calling thread alone, and in the group `simulate_all_threads` on every core. A change to the simulation shows its numbers before and after, as [`rust.md`](../../../.github/conventions/rust.md) requires. On an Intel Core i9-9900K (8 cores, 16 threads) with DDR4-3200 memory:

| Particles | One thread | All threads |
|-----------|------------|-------------|
| 10,000    | 0.11 ms    | 0.11 ms     |
| 100,000   | 1.3 ms     | 0.7 ms      |
| 1,000,000 | 17 ms      | 10 ms       |

At 10,000 particles, the simulation stays on one thread (see section 5). Beyond, it is bound by the bandwidth of the memory more than by the cores: each particle is read and written several times per frame.

What only a real window and a real GPU show is checked by hand with the example, which draws a floor with a pillar in its middle, and an emitter of each kind around it:

```
cargo run -p fresnel_particles --example particles
```

The sparks of the fountain, added to what is behind them, glow brighter where they overlap, fall under gravity, and are hidden by the pillar while the fountain circles behind it. The smoke of the chimney, blended by its opacity, rises, grows, turns and fades out. The magic drifts slowly around its centre, slowed by its drag. `Space` bursts 300 sparks above the centre of the floor, and `Escape` or the close button quits. The example writes its images, and its log file, to the `fresnel_particles_example` folder of the temporary folder of the system.
