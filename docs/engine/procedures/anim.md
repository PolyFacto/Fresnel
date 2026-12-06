# Animation procedure

This document describes how the engine animates sprites, through the `fresnel_anim` crate (see [`overview.md`](../design/overview.md)). It covers drawing a sprite sheet and its depth sheet, writing an animation file, playing an animation on an entity, writing it in a scene, switching it and turning the entity, when the engine plays the animations, their hot reload, how to see them in Tracy, and how to test the crate.

## 1. Draw a sprite sheet and its depth sheet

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

An animation can also have a depth sheet: the depth maps of its frames, laid out as its sprite sheet, in a 16-bit grey PNG image of the same size (see [`render.md`](render.md), section 8, for their encoding). Each frame shown then has its own depths, in each direction: a pre-rendered object, such as a door that opens or a character rendered from a 3D model, hides and is hidden by what stands around it as the frame shown does. The depth sheet is rendered from the model with the sprite sheet.

## 2. Write an animation file

An animation is an asset of its own (see [`assets.md`](assets.md)): a file of extension `.anim`, written in [RON](https://github.com/ron-rs/ron), which the engine reads with the `AnimationLoader`:

```ron
(
    sheet: "hero/walk.png",
    depth_sheet: Some("hero/walk_depth.png"),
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
| `depth_sheet`       | `Some` with the path of the depth sheet, of the size of the sprite sheet, or `None` for none (see section 3)     | `None`  |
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

Each frame, the animator advances its time, then sets the `image` of the sprite to the sheet of the animation and its `region` to the frame shown, in the direction the entity faces. An animation with a depth sheet also sets the `depth_map` of the sprite to it: the region gives the depths of the frame shown. The other fields of the sprite, its normal map, its ORM map, its placement, its anchor, its scale and its orientation, stay the game's: the anchor is a fraction of the frame, the feet of a character at `(0.5, 1.0)`.

An animation without a depth sheet leaves the sprite the depth map the game gave it, if any, which must then be the size of its sheet (see [`render.md`](render.md)). After an animation with a depth sheet, it gives it back: the animator keeps the depth map the sprite had before its first depth sheet, and sets it again when an animation without one plays. A character can thus mix animations with and without depth sheets.

Until the animation, its sheet and its depth sheet are loaded, its time does not run, and the sprite shows its own image and depth map: those given to the `Sprite`, such as a standing pose, or the first frame on its own. The same goes when one of them fails to load, and the error is logged. A game that waits for its assets to load before spawning, behind a loading screen, never shows it.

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
- They also hold, as `game_depth_map`, the depth map of the game the animator keeps while it shows a depth sheet, written by a save so that it is given back after it is read: `Kept(Some("hero/standing_depth.png"))`, or `Kept(None)` when the game gave the sprite none. It is `OnSprite` when the animator shows no depth sheet. The sprite holds the depth sheet shown, as its `depth_map`.
- `speed`, `facing` and `game_depth_map` can be left out: they take the values `Animator::new` gives them, `OnSprite` for `game_depth_map`.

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

- `play` with the animation already played does nothing: a system can call it every frame without starting the animation again. Another animation starts from its first frame, then advances by the time of the frame it is switched in. Until the sheets of the new animation are loaded, the sprite keeps the frame and the depths it shows, and the new animation waits at its start: an animation played once is never over before it is seen.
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

With the hot reload of the assets (see [`assets.md`](assets.md)), editing an animation file, its sheet or its depth sheet shows the change on the next frames, without restarting the game:

- an animation file reloaded keeps the time of its animators, and its sheet and its depth sheet are asked for again, in case their paths changed: an animation file that loses its depth sheet gives the sprites the depth map of the game back;
- a sheet reloaded is drawn in its new version, as any image, and a depth sheet as any depth map (see [`render.md`](render.md));
- an animation reloaded with fewer frames or directions stays within them: its animators bring their time within its new duration, and show the row closest to the direction they face, or its last row if they face none and showed a row it no longer has.

## 7. See the animations in Tracy

When profiling is enabled (see [`profile.md`](profile.md)), each frame shows an `animate sprites` zone, the animation of every animator. The loads of the animation files show up as those of any asset.

## 8. Test the crate

```
cargo test -p fresnel_anim
```

The tests need no window and no GPU. They read animation files, valid and not, and check the frame shown over time, in a loop and once, the region of each frame and direction, and the row chosen for each direction faced. Others write animation files, sheets and depth sheets to a temporary folder, load them through the assets, and play them on sprites: the frames shown over time, the direction kept when turning, switching to another animation, an animation played once that finishes, the speed, a sprite left as it is until its animation and its sheets load, an animation file reloaded with another sheet, the depth sheet shown with the frame and the direction, the depth map of the game kept without a depth sheet and given back after one, an animation file reloaded with and without a depth sheet, a depth sheet reloaded, and the animators written to and read from the formats of the ECS, with the depth map of the game they keep.
