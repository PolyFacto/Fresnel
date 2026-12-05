# Debug procedure

This document describes the debug tools of the engine, used during development only, through the `fresnel_debug` crate (see [`overview.md`](../design/overview.md)). It covers drawing lines, rectangles, circles and shapes in the world, the frame the lines last, seeing the shapes of the physics, showing and hiding the debug drawing, how it is left out of the release builds, and how to test the crate. The in-game console and the on-screen statistics come later, with the runtime UI.

## 1. Draw in the world

The `DebugDraw` resource, in the prelude of `fresnel_engine`, collects the lines drawn during a frame. A system of the frame schedule draws with it, in world space:

```rust
fn draw_routes(mut debug: ResMut<DebugDraw>, mut routes: Query<&Route>) {
    for route in &mut routes {
        for pair in route.points.windows(2) {
            debug.line(pair[0], pair[1], [255, 200, 0, 255]);
        }
    }
}
```

| Method                                  | Draws                                                                                                                   |
|-----------------------------------------|-------------------------------------------------------------------------------------------------------------------------|
| `line(from, to, color)`                 | A line between two world positions                                                                                      |
| `rect(centre, size, color)`             | A rectangle lying on the horizontal plane at the height of `centre`, aligned with the `x` and `y` axes, of `size` tiles |
| `circle(centre, radius, color)`         | A circle lying on the horizontal plane at the height of `centre`, of `radius` tiles, with `CIRCLE_SEGMENTS` (32) lines  |
| `shape(position, shape, height, color)` | A `Shape` of the physics centred on `position`, rising `height` tiles: a box for a rectangle, a cylinder for a circle   |
| `collider(position, collider)`          | The shape of a `Collider`, in `BODY_COLOR`, green                                                                       |
| `sensor(position, sensor)`              | The area of a `Sensor`, in `SENSOR_COLOR`, yellow                                                                       |

The colours are those of the lines of the renderer: in sRGB, followed by the opacity, `[255, 0, 0, 255]` for an opaque red.

A shape is drawn as the physics sees it (see [`physics.md`](physics.md)): its outline at the height of its position and at its top, joined by vertical lines on the corners of a box, or on the left and the right of a cylinder, as the screen shows it. A shape of no height, or of an infinite height, which covers every height, is drawn by its outline at the height of its position only. A negative or NaN size or height counts as `0.0`, as in the physics.

The renderer draws the lines over the sprites, without depth: a line behind a wall is still seen. How it projects them, how wide they are and how many a frame draws is described in [`render.md`](render.md).

## 2. Draw each frame

The lines last one frame: the game loop forgets them at the start of each frame, before the ticks, with `begin_frame`, keeping their memory for the next frames, and draws them at its end, after the frame schedule (see [`engine.md`](engine.md)). A system that draws every frame keeps its lines on the screen.

The lines are drawn from the systems of the frame schedule. A system of the tick schedule can draw too, but its lines show only on the frames that run a tick, once per tick they run: they flicker when the screen runs faster than the ticks. To draw where the frame draws a moving entity, between two ticks, use `position.interpolate(time.alpha())` (see [`engine.md`](engine.md)).

## 3. See the shapes of the physics

While the debug drawing is shown, the engine draws the shape of each entity that has a `Collider` or a `Sensor` and a `Position`, at the end of the frame schedule, where the frame draws the entity: the bodies in green, the sensors in yellow. The game does nothing for it.

## 4. Show and hide

The debug drawing is hidden when the game starts. The `debug_draw` action (`TOGGLE_ACTION`) shows and hides it, and is bound to `F1` (`DEFAULT_TOGGLE_KEY`) by default. The engine declares it before the setup of the game, which can bind it to other keys or buttons, and toggles the drawing when it is pressed, at the start of the frame (see [`input.md`](input.md)):

```rust
fn set_up(setup: &mut Setup<'_>) {
    if let Some(toggle) = setup.input.find::<ButtonAction>(fresnel_engine::debug::TOGGLE_ACTION) {
        setup.input.bind(toggle, GamepadButton::Back);
    }
}
```

A system shows or hides it itself with `set_visible` or `toggle`, and reads whether it is shown with `is_visible`. `DebugDraw::new` panics if the input already has an action named `debug_draw`: a game does not declare one of its own. While it is hidden, drawing records nothing: a system that computes many lines checks `is_visible` first, and skips the work.

## 5. Release builds

Debug drawing is left out of the release builds, those built without `debug_assertions`, as `cargo build --release` does. `fresnel_debug::ENABLED` says whether it is built in:

- the `debug_draw` action is not declared, so that it is not shown in the menu where the player rebinds the actions;
- the debug drawing is never shown, even with `set_visible(true)`;
- every method that draws returns at once, and is inlined, so that the compiler can remove the call; what the game computes to draw, though, is still computed, unless it checks `is_visible` first;
- the engine does not run the system that draws the shapes of the physics.

The game calls the same API in every build: it does not need a feature or a `cfg` of its own. To see the debug drawing in an optimised build, for example to measure the frame rate of a large level, a game adds a profile of its own to its `Cargo.toml`, built with `cargo run --profile dev-optimised`:

```toml
[profile.dev-optimised]
inherits = "release"
debug-assertions = true
```

## 6. Test the crate

```
cargo test -p fresnel_debug
cargo test -p fresnel_debug --release
```

The tests need no window and no GPU. In the development builds, they check the action declared and bound to its key, which shows then hides the drawing, the lines forgotten at the start of each frame, the sides of a rectangle, the loop of a circle on its radius, the boxes and the cylinders joined on their corners and on the sides of the screen, the shapes of no or infinite height drawn by their outline only, the negative sizes, and the colours of the colliders and of the sensors. In the release builds, they check that the action is not declared and that nothing is shown nor drawn: the CI runs them in a release build on Windows (see [`ci.yml`](../../../.github/workflows/ci.yml)).

The drawing of the lines by the GPU is tested with the renderer (see [`render.md`](render.md)), and the shapes of the physics drawn by the game loop with the engine (see [`engine.md`](engine.md)).
