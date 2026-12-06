# Engine procedure

This document describes how a game uses the engine, through the `fresnel_engine` crate (see [`overview.md`](../design/overview.md)). It covers depending on the engine, setting up an app, its world, its scenes and its systems, moving entities between two ticks, what the game loop does each frame, quitting, seeing the frames in Tracy, and how to test the crate, run the demos and generate the sprites of `light_room`.

## 1. Depend on the engine

A game depends on `fresnel_engine` only. It re-exports each module of the engine under its own name, `fresnel_engine::ecs`, `::input`, `::render`, `::anim`, `::audio`, `::debug`, `::assets`, `::scene`, `::spatial`, `::physics`, `::math`, `::platform`, `::jobs`, `::log` and `::profile`, whose procedures describe their API (see [`CLAUDE.md`](../../../CLAUDE.md)). The prelude holds what most games use:

```rust
use fresnel_engine::prelude::*;
```

The `hot_reload` feature of `fresnel_engine` turns on the hot reload of the assets and of the scenes, during development: it is off by default, and in shipped builds (see [`assets.md`](assets.md) and [`scene.md`](scene.md)).

## 2. Set up an app

An `App` is a game: its settings, its setup and its systems. `run` starts it, on the main thread, and returns once the game ends:

```rust
let projection = IsoProjection::new(Vec2::new(128.0, 64.0), 64.0);
App::new(AppConfig::new("my_game", env!("CARGO_PKG_VERSION"), projection))
    .setup(set_up)
    .add_tick_system(move_player)
    .add_frame_system(follow_player)
    .run()?;
```

`AppConfig::new` takes the name of the game, its version and the isometric projection of its art. It holds the settings of each module the app starts, which the game can change before `run`:

| Field     | Settings                                                                                                       | Default                                              |
|-----------|----------------------------------------------------------------------------------------------------------------|------------------------------------------------------|
| `log`     | The log file (see [`log.md`](log.md))                                                                          | `logs/<name>.log`, relative to the working folder    |
| `jobs`    | The job system (see [`jobs.md`](jobs.md))                                                                      | One worker per logical core but one                  |
| `window`  | The window (see [`platform.md`](platform.md))                                                                  | Titled with the name, 1280×720, resizable            |
| `render`  | The renderer (see [`render.md`](render.md))                                                                    | The projection, 1920×1080 of reference, black, vsync |
| `assets`  | The assets (see [`assets.md`](assets.md))                                                                      | Read from `assets/`, relative to the working folder  |
| `spatial` | The spatial index and the index of the physics (see [`spatial.md`](spatial.md) and [`physics.md`](physics.md)) | Cells of 4 tiles                                     |
| `physics` | The gravity of the physics (see [`physics.md`](physics.md))                                                    | 30 tiles per second squared                          |
| `audio`   | The audio (see [`audio.md`](audio.md))                                                                         | The default audio device                             |

`run` starts the logs, the jobs, the window, the renderer, the assets, the scenes and the audio, in this order. It returns an `AppError` if one of them cannot start, and writes it to the log file once the logs are started, and panics if a step of the setup or a system panics. The audio never stops the game from starting: without an audio device, it is silent (see [`audio.md`](audio.md)).

## 3. Set up the world

Each step given to `setup` runs once, in order, before the first frame. It gets a `Setup`, which gives the world, the assets, the scenes, the input and the audio:

```rust
fn set_up(setup: &mut Setup<'_>) {
    let movement = setup.input.add_axis_2d("move");
    setup.input.bind(movement, Axis2dBinding::WASD);
    setup.world.insert_resource(Controls { movement });

    let hero = setup.assets.load::<Image>("hero.png");
    setup.world.spawn(Camera::new(WorldPos::ZERO));
    setup.world.spawn((Player, Position::new(WorldPos::ZERO), Sprite::new(hero, WorldPos::ZERO)));
}
```

The actions are declared and bound as described in [`input.md`](input.md). The game keeps their handles in a resource of its own, here `Controls`, for its systems to read. In the development builds, the input already holds the `debug_draw` action, which shows and hides the debug drawing (see [`debug.md`](debug.md)).

The app registers the loaders of the animation files (see [`anim.md`](anim.md)), of the sounds (see [`audio.md`](audio.md)) and of the scenes (see [`scene.md`](scene.md)) before the setup. Once the setup is done, it moves the assets, the scenes and the audio into the world, where the systems find them as the `Assets`, the `Scenes` and the `Audio` resources: the world given to the setup does not hold them yet. The setup creates the groups of sounds, sets the listener and starts the music with `setup.audio`.

### Spawn the scenes

The levels of a game are scenes, loaded from files (see [`scene.md`](scene.md)). The game registers on its `App` the component and resource types its scenes hold, and spawns them from the setup:

```rust
App::new(config)
    .register_component::<Player>()
    .setup(|setup| {
        setup.scenes.spawn(setup.assets.load::<Scene>("levels/forest.scene"));
    })
```

- `register_component` and `register_resource` panic if the type is not serialised, or if another type is registered under its name. The engine registers its own serialised components: `position`, `include`, `collider`, `velocity`, `gravity`, `sensor`, `sprite`, `animator`, `camera`, `light` and `post_process_volume`, and its serialised resource, `ambient_light` (see [`render.md`](render.md)).
- A serialised type implements the traits of `serde` (see [`ecs.md`](ecs.md)), which the engine re-exports, so that the game depends on `fresnel_engine` only. Its derives name the re-export:

  ```rust
  use fresnel_engine::serde::{Deserialize, Serialize};

  #[derive(Clone, Serialize, Deserialize)]
  #[serde(crate = "fresnel_engine::serde")]
  struct Player;
  impl Component for Player {
      const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("player");
  }
  ```

- The game loop spawns each scene once its files are loaded, at the start of a frame (see section 6): the setup and the first frames do not see its entities yet.
- Once the setup is done, a system spawns more scenes with `ResMut<Scenes>` and `ResMut<Assets>`. Despawning a scene needs the world itself: an exclusive system takes the `Scenes` out of the world with `remove_resource`, calls `despawn(world, id)`, then inserts them back, or the game loop panics at the next frame. Saving the world only reads it: an exclusive system calls `save(world, assets)` with the `Scenes` and the `Assets` of the world (see [`scene.md`](scene.md)).
- A scene gives each entity its `sprite`, and its `animator` when it is animated, their images and animations written as the paths of their files (see [`render.md`](render.md) and [`anim.md`](anim.md)), as the scenes of the `scene_walk` demo do (see section 10).
- `app.scene_types()` gives the registered types, so that the tests of a game read its scene files without running it, with `World::read_text` (see [`ecs.md`](ecs.md)), within `Assets::reading`, which reads the handles of the sprites and the animators (see [`assets.md`](assets.md)).

## 4. Add systems

The systems of the game run in two schedules (see [`ecs.md`](ecs.md)):

| Method             | Schedule | Runs                                       | Reads the actions with |
|--------------------|----------|--------------------------------------------|------------------------|
| `add_tick_system`  | Tick     | `TICK_RATE_HZ` (60) times per second       | `actions.tick()`       |
| `add_frame_system` | Frame    | Once per frame, whatever the screen's rate | `actions.frame()`      |

The engine keeps nine resources in the world, which the systems read:

| Resource       | Use                                                                                                       |
|----------------|-----------------------------------------------------------------------------------------------------------|
| `Actions`      | The state of the actions for the tick and for the frame, and the input, to rebind them while running      |
| `Time`         | The time elapsed since the previous frame, `delta`, and how far the frame is between two ticks, `alpha`   |
| `Exit`         | Whether a system asked to exit (see section 7)                                                            |
| `SpatialIndex` | The entities near a point or inside an area (see [`spatial.md`](spatial.md))                              |
| `Physics`      | The state of the physics between its systems: games do not use it (see [`physics.md`](physics.md))        |
| `Assets`       | The assets: `Res<Assets>` reads them, `ResMut<Assets>` loads more (see [`assets.md`](assets.md))          |
| `Scenes`       | The scenes: a system spawns more, an exclusive system despawns them or saves the world (see section 3)    |
| `Audio`        | The audio: `ResMut<Audio>` plays sounds, from the frame schedule only (see [`audio.md`](audio.md))        |
| `DebugDraw`    | Lines drawn in the world for debugging, during development only (see [`debug.md`](debug.md))              |

```rust
fn move_player(mut players: Query<(&mut Position, &Player)>, actions: Res<Actions>, controls: Res<Controls>) {
    let direction = actions.tick().axis_2d(controls.movement);
    for (position, _) in &mut players {
        position.current += Vec3::new(direction.x, direction.y, 0.0) * TICK_DURATION.as_secs_f32();
    }
}
```

The game loop updates the input and samples it before each tick (see [`input.md`](input.md)): the game never calls `update` nor `sample_tick` itself. Removing a resource of the engine makes the game loop panic.

## 5. Move entities between two ticks

The simulation runs at 60 ticks per second, and the screen at its own rate. A sprite moved by the ticks alone would stutter: some frames would see no tick, others two. The `Position` component, defined in `fresnel_spatial` and re-exported by the engine (see [`spatial.md`](spatial.md)), smooths it out:

- the systems of the tick schedule move `position.current`, themselves or through a `Velocity` and a `Gravity` that the physics follows (see [`physics.md`](physics.md));
- before each tick, the game loop keeps the current position as the previous one;
- each frame, before the systems of the frame schedule, the `Sprite` of each entity that has a `Position` is placed freely at the position between the previous tick and the current one, `alpha` of the way, and the `Light` of each entity that has a `Position` is moved there too (see [`render.md`](render.md)).

The frame is thus drawn up to one tick behind the simulation. The renderer finds the sprites in view through the `SpatialIndex`, which holds only the entities that have a `Position`: every sprite the game draws has one, a tile of the floor included, which never moves (see [`render.md`](render.md)). `position.teleport(p)` moves an entity at once, without drawing it on the way; `position.interpolate(time.alpha())` gives where the frame draws it, for a camera that follows it for example.

`Position` is part of the simulation: snapshots capture it, and the binary and text formats write its current position, under the name `position` (see [`ecs.md`](ecs.md)).

## 6. The game loop

Each frame, the game loop:

1. reads the events of the window, updates the assets (see [`assets.md`](assets.md)), and spawns the scenes whose files are loaded (see [`scene.md`](scene.md));
2. updates the actions, and starts the frame of the `DebugDraw`, which forgets the lines of the previous frame and shows or hides them when the `debug_draw` action was just pressed (see [`debug.md`](debug.md));
3. runs the tick schedule as many times as the time elapsed since the previous frame requires, each tick after keeping the previous positions and sampling the actions, starting with the rebuild of the `SpatialIndex`, and ending with the physics, after the systems of the game: it moves the bodies by their velocity and their gravity, and fills the sensors (see [`physics.md`](physics.md));
4. runs the frame schedule once, after updating `Time`, starting with the rebuild of the `SpatialIndex` and the placement of the sprites and the lights of the entities that have a `Position`, and ending with the animation of the sprites of the entities that have an `Animator` (see [`anim.md`](anim.md)), after the systems of the game, then, in the development builds, the debug drawing of the shapes of the physics, when it is shown;
5. updates the audio: starts the sounds played by the systems, and moves the listener and the sounds that follow entities (see [`audio.md`](audio.md));
6. draws the world, and the lines of the debug drawing over it (see [`render.md`](render.md)).

The time that does not make a whole tick waits for the next frames, so that the simulation runs 60 ticks per second over time. A frame adds at most 250 ms to the simulation, 15 ticks: after a longer one, such as a pause in a debugger, the game slows down instead of running many ticks to catch up, which would make the next frame longer still.

## 7. Quit

The game ends when the player closes the window, or when a system asks for it:

```rust
fn quit_on_request(actions: Res<Actions>, controls: Res<Controls>, mut exit: ResMut<Exit>) {
    if actions.frame().just_pressed(controls.quit) {
        exit.request();
    }
}
```

The game loop stops at the end of the tick or of the frame that asked for it, without drawing it, then writes the log lines still buffered to the log file.

## 8. See the frames in Tracy

When profiling is enabled (see [`profile.md`](profile.md)), each frame of the game loop is marked in Tracy, which shows the time each frame takes and the zones of the modules inside it.

## 9. Test the crate

```
cargo test -p fresnel_engine
```

The tests need no window and no GPU: they run the game loop on a world, frame by frame, with the events of the platform built by hand. They check the number of ticks each frame runs, the time left over for the next frames and the limit of a long frame, the actions seen by the ticks and by the frames, the interpolation of the sprites and the lights between two ticks, the spatial index the ticks leave, the physics that moves the bodies after the systems of the game, the animation of the sprites after the systems of the game, the update of the audio, which starts the sounds and follows the entities on the silent output, a scene loaded from its file with every component of the physics, whose bodies the game loop then moves, a scene of sprites, animators, cameras and lights, loaded then saved, and a scene of an unknown type, which fails and leaves the world as it was, the debug drawing, hidden at first, shown by its action with the shapes of the physics where the frame draws them and the lines of the ticks, then forgotten at the next frame, and quitting.

## 10. Run the demos

The demos are small games made with the engine only. Each one is a package of the workspace, in its own folder of `examples/`, with its assets next to it: its images, and its animations, sounds and scenes when it has some:

```
examples/<demo>/
├── Cargo.toml
├── src/main.rs
└── assets/
```

The CI builds them on every target, with the rest of the workspace, and runs their tests: those of a demo with scenes read its scene files, and check that the images and the animations they name exist. What only a real window, a real GPU and real devices show is checked by hand with them. Their log file is written to the `fresnel_<demo>` folder of the temporary folder of the system.

| Demo         | Shows                                                                                                                 | Run                       |
|--------------|-----------------------------------------------------------------------------------------------------------------------|---------------------------|
| `grid_walk`  | A character walking on an isometric grid, with the keyboard or a gamepad                                              | `cargo run -p grid_walk`  |
| `scene_walk` | An animated character that walks, jumps and collides with walls and crates, in a room loaded from a scene, with sound | `cargo run -p scene_walk` |

In both demos, `WASD`, the arrows, the left stick or the D-pad move the character, in the direction they point on the screen, and `Escape`, the start button or the close button quits. In `grid_walk`, the character never leaves the floor.

In `scene_walk`, `Space` or the south button of a gamepad jumps, onto the crates and the stacks of two crates too, and `F1` or the back button shows and hides the shapes of the physics, in the development builds. The room is the scene `levels/room.scene`, made of the groups of `groups/`: the floor, the walls and the crates. Each entity of the scenes holds its sprite, and the character its animator. The walls and the crates stand on tiles without floor, and the crate at the bottom of a stack has no top, which would hide the bottom of their image (see [`render.md`](render.md)). The front edges of the room are walls without a sprite, which only the debug drawing shows. Steps, jumps and landings are heard on the character, which is the listener. With `cargo run -p scene_walk --features hot_reload`, editing a scene file spawns the room again, and editing an image or an animation shows it at once.

### Generate the sprites of `light_room`

The `light_room` package holds the sprites of the demo of advanced rendering: simple primitives, rendered with their image, their normal map, their depth map and their ORM map (see [`render.md`](render.md)), by a generator, the `generate` binary of the package. The generated files are committed, in its `assets/images/` folder. The generator is run by hand, after changing it:

```
cargo run -p light_room --bin generate --release
```

It writes the 84 files again, and prints the size and the anchor of each sprite. The test of the binary renders them again and checks that the committed files are the ones it writes, byte for byte, through their Git LFS pointers when only those are checked out, as in the CI: a change to the generator, or to an encoding of the maps, that changes a file fails it until the generator is run again. The rendering uses arithmetic and square roots only, which give the same bits on every platform.

Each primitive is rendered through the projection of the demos, tiles of 128×64 pixels and 64 pixels per unit of height, at the reference resolution: one pixel of its image is one reference pixel. Its anchor is the centre of its base, or of the top face of a floor tile, and in the middle of the width of its image:

| Primitive  | Shape                                                  | Orientation | Size, in pixels | Anchor           |
|------------|--------------------------------------------------------|-------------|-----------------|------------------|
| `floor`    | A box of 1×1 tile, 0.125 unit thick under its top face | `Flat`      | 132×76          | `(0.5, 34/76)`   |
| `wall_x`   | A box 1 tile long along `x`, 0.25 thick, 2 units high  | `Upright`   | 84×172          | `(0.5, 150/172)` |
| `wall_y`   | A box 1 tile long along `y`, 0.25 thick, 2 units high  | `Upright`   | 84×172          | `(0.5, 150/172)` |
| `cube`     | A cube of 1 tile                                       | `Upright`   | 132×132         | `(0.5, 98/132)`  |
| `sphere`   | A sphere 1 tile wide                                   | `Upright`   | 132×132         | `(0.5, 98/132)`  |
| `cylinder` | A vertical cylinder 1 tile wide and 1 unit high        | `Upright`   | 132×132         | `(0.5, 98/132)`  |
| `capsule`  | A vertical capsule 0.5 tile wide and 1 unit high       | `Upright`   | 68×100          | `(0.5, 82/100)`  |

Each one comes in three materials:

| Material | Colour                                              | Roughness   | Metallic |
|----------|-----------------------------------------------------|-------------|----------|
| `rough`  | A light grey, `(200, 200, 200)`                     | 0.9 (`230`) | `0`      |
| `smooth` | The same light grey: only the roughness differs     | 0.15 (`38`) | `0`      |
| `metal`  | Gold, `(255, 227, 157)`, the colour of glTF for it  | 0.3 (`77`)  | `255`    |

The files of a primitive in a material are named after both: `cube_metal.png` is the image, `cube_metal_normal.png` its normal map, `cube_metal_depth.png` its depth map and `cube_metal_orm.png` its ORM map.

- **Image.** The colour of the material, not lit: the renderer lights it. Its alpha is the part of each pixel the shape covers, from 4×4 samples, and at least 2 pixels around the shape are fully transparent.
- **Normal map.** The mean of the normals of the shape under the samples of each pixel, turned into the space of the camera by `world_to_camera`.
- **Depth map.** The depth of the shape at the centre of each pixel, or at its sample nearest to the centre on the edges of the shape, minus the depth the sprite gives it (see [`render.md`](render.md)): a sprite drawn with it hides and is hidden as the shape would be.
- **ORM map.** The roughness and the metallic of the material, without ambient occlusion: the shapes are convex and alone, so nothing hides the ambient light from them.
