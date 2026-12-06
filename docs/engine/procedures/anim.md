# Animation procedure

This document describes how the engine animates sprites, through the `fresnel_anim` crate (see [`overview.md`](../design/overview.md)). It covers drawing a sprite sheet, writing an animation file, playing an animation on an entity, writing it in a scene, switching it and turning the entity, when the engine plays the animations, their hot reload, how to see them in Tracy, and how to test the crate.

## 1. Draw a sprite sheet

The frames of an animation are stored in one image, its sprite sheet: a grid of cells of the same size, from the top left corner of the image, without gaps.

- Each column is a frame, from the left to the right, in the order they are shown.
- Each row is a direction the entity faces. A sheet of one row shows the same frames whatever the direction.
- Row `k` of `n` directions faces the direction of the ground plane `k × 360° / n` from `+x` towards `+y`: row 0 faces `+x`, down and to the right on the screen, and the rows turn clockwise as seen on the screen.

| Directions | Rows, from the top                                                    |
|------------|-----------------------------------------------------------------------|
| 1          | Any direction                                                         |
| 4          | The 4 directions of the grid: down-right, down-left, up-left, up-right |
| 8          | Down-right, down, down-left, left, up-left, up, up-right, right       |

The sprites are filtered: each frame is drawn without the pixels of the frames around it (see [`render.md`](render.md)). The images are HD, so a frame is drawn at the size of its cell, at the scale of its sprite.

## 2. Write an animation file

An animation is an asset of its own (see [`assets.md`](assets.md)): a file of extension `.anim`, written in [RON](https://github.com/ron-rs/ron), which the engine reads with the `AnimationLoader`:

```ron
(
    sheet: "hero/walk.png",
    frame_size: (128, 192),
    directions: 8,
    frames: 12,
    frame_duration_ms: 80,
    mode: Loop,
)
```

| Field               | Value                                                                                                            | Default |
|---------------------|------------------------------------------------------------------------------------------------------------------|---------|
| `sheet`             | The path of the sprite sheet, relative to the root folder of the assets, as every path given to `Assets::load`   |         |
| `frame_size`        | The width and the height of one cell, in pixels                                                                  |         |
| `directions`        | The number of rows of the sheet, at least 1                                                                      | `1`     |
| `frames`            | The number of columns of the sheet, at least 1                                                                   |         |
| `frame_duration_ms` | How long each frame is shown, in milliseconds, such as `80` or `41.67`. Every frame of the animation lasts as long | |
| `mode`              | `Loop`: starts again after its last frame, such as a walk. `Once`: stays on its last frame, such as a jump       | `Loop`  |

A file that misses a field without a default, has a field it does not know, a size, a number of directions or frames of zero, a duration that is not a positive number, or a total duration too long to count fails to load, and the error is logged.

## 3. Play an animation

The `Animator` component plays an animation on the `Sprite` of its entity (see [`render.md`](render.md)). The game loads the animation, and spawns the entity with both:

```rust
let idle = assets.load::<Animation>("hero/idle.anim");
let standing = assets.load::<Image>("hero/standing.png");
world.spawn((
    Position::new(start),
    Sprite::new(standing, start).with_anchor(Vec2::new(0.5, 1.0)),
    Animator::new(idle),
));
```

Each frame, the animator advances its time, then sets the `image` of the sprite to the sheet of the animation and its `region` to the frame shown, in the direction the entity faces. The other fields of the sprite, its depth map, its normal map, its ORM map, its placement, its anchor, its scale and its orientation, stay the game's: the anchor is a fraction of the frame, the feet of a character at `(0.5, 1.0)`.

Until the animation and its sheet are loaded, its time does not run, and the sprite shows its own image: the image given to `Sprite::new`, such as a standing pose, or the first frame on its own. A game that waits for its assets to load before spawning, behind a loading screen, never shows it.

| Field or method         | Use                                                                                                            |
|-------------------------|----------------------------------------------------------------------------------------------------------------|
| `Animator::new(handle)` | Plays the animation from its start, at speed `1.0`, facing `+x`                                                |
| `with_facing(facing)`   | The same animator, facing `facing`                                                                             |
| `speed`                 | How fast it plays: `2.0` twice as fast, `0.0` paused. A negative speed pauses it too                           |
| `facing`                | The direction the entity faces, on the ground plane (see section 4)                                            |
| `play(handle)`          | Switches to another animation, from its start (see section 4)                                                  |
| `restart()`             | Plays the animation again from its start                                                                       |
| `animation()`           | The animation played                                                                                           |
| `time()`, `frame()`     | The time since the start of the animation, and the frame shown, to sync a sound or an effect with a frame      |
| `direction()`           | The row of the sheet shown                                                                                     |
| `is_finished()`         | Whether an animation of mode `Once` showed its last frame for its whole duration. Always `false` for a loop    |

The animator is part of the presentation, like the sprite: snapshots leave it out (see [`ecs.md`](ecs.md)).

### In a scene

A scene and a save hold the animator under the name `animator`, next to the sprite it plays on (see [`scene.md`](scene.md) and [`render.md`](render.md)). Its animation is written as the path of its file, relative to the root folder of the assets (see [`assets.md`](assets.md)):

```ron
"sprite": (image: "hero/standing.png", anchor: (0.5, 1.0)),
"animator": (animation: "hero/idle.anim", speed: 1.0, facing: (0.0, 1.0)),
```

- The formats hold what the animator plays, its `animation`, its `speed` and its `facing`, and not where it is: an animator read plays its animation from its start.
- `speed` and `facing` can be left out: they take the values `Animator::new` gives them.

## 4. Switch the animation and turn the entity

A system switches the animation with `play`, from the tick schedule or from the frame schedule:

```rust
fn animate_hero(mut heroes: Query<(&mut Animator, &Hero)>, animations: Res<HeroAnimations>) {
    for (animator, hero) in &mut heroes {
        let animation = if hero.velocity == Vec2::ZERO { animations.idle } else { animations.walk };
        animator.play(animation);
        animator.facing = hero.velocity;
    }
}
```

- `play` with the animation already played does nothing: a system can call it every frame without starting the animation again. Another animation starts from its first frame, then advances by the time of the frame it is switched in. Until the sheet of the new animation is loaded, the sprite keeps the frame it shows, and the new animation waits at its start: an animation played once is never over before it is seen.
- `facing` is a direction of the ground plane, in world units: `+x` and `+y`, whatever its length. The animation shows the row of its sheet closest to it. A zero `facing` keeps the last direction shown, so a game can copy the velocity of a character into it: the character stays turned the way it walked when it stops.
- Changing `facing` keeps the time of the animation: a character that turns while it walks does not start its step again.

The handles of the animations are kept in a resource of the game, here `HeroAnimations`, loaded in its setup.

## 5. When the animations are played

The engine runs the animation of the sprites at the end of the frame schedule, after the systems of the game (see [`engine.md`](engine.md)), by the time of the frame, `Time::delta`. An animation switched by a system of the frame schedule shows in the same frame; one switched by a tick, in the frame that follows it.

A game that uses `fresnel_anim` without the engine registers the loader, and calls `play_animations` once per frame, after `assets.update()`:

```rust
assets.register_loader(AnimationLoader);
// Each frame:
play_animations(world.query::<(&mut Animator, &mut Sprite)>(), &mut assets, delta);
```

## 6. Hot reload

With the hot reload of the assets (see [`assets.md`](assets.md)), editing an animation file or its sheet shows the change on the next frames, without restarting the game:

- an animation file reloaded keeps the time of its animators, and its sheet is asked for again, in case its path changed;
- a sheet reloaded is drawn in its new version, as any image (see [`render.md`](render.md));
- an animation reloaded with fewer frames or directions stays within them: its animators bring their time within its new duration, and show the row closest to the direction they face, or its last row if they face none and showed a row it no longer has.

## 7. See the animations in Tracy

When profiling is enabled (see [`profile.md`](profile.md)), each frame shows an `animate sprites` zone, the animation of every animator. The loads of the animation files show up as those of any asset.

## 8. Test the crate

```
cargo test -p fresnel_anim
```

The tests need no window and no GPU. They read animation files, valid and not, and check the frame shown over time, in a loop and once, the region of each frame and direction, and the row chosen for each direction faced. Others write animation files and sheets to a temporary folder, load them through the assets, and play them on sprites: the frames shown over time, the direction kept when turning, switching to another animation, an animation played once that finishes, the speed, a sprite left as it is until its animation and sheet load, an animation file reloaded with another sheet, and the animators written to and read from the formats of the ECS.
