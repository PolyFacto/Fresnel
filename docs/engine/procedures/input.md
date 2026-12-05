# Input procedure

This document describes how a game reads the player's actions, through the `fresnel_input` crate (see [`overview.md`](../design/overview.md)). It covers declaring actions, binding them to keys, mouse buttons and gamepad inputs, changing the bindings while the game runs, reading the actions once per frame and once per fixed tick, and how to test the crate.

## 1. Declare the actions

The game reads actions, such as "jump" or "move", rather than keys and buttons. It declares each action once, in an `Input`, with a name, and keeps the handle it gets back:

```rust
let mut input = fresnel_input::Input::new();
let jump = input.add_button("jump");
let zoom = input.add_axis("zoom");
let movement = input.add_axis_2d("move");
```

| Kind           | Declared with | State                                                                    |
|----------------|---------------|--------------------------------------------------------------------------|
| `ButtonAction` | `add_button`  | Pressed, just pressed, just released                                     |
| `AxisAction`   | `add_axis`    | A value from `-1.0` to `1.0`                                             |
| `Axis2dAction` | `add_axis_2d` | A vector no longer than `1.0`, `x` to the right and `y` down, as a stick |

Each name is used by one action only, of any kind: declaring a second action with the same name panics. A handle is only meaningful for the input that declared it. `input.find::<ButtonAction>("jump")` finds an action by its name, to apply the bindings the player saved for example, and `input.name(jump)` gives the name of an action.

## 2. Bind the actions

`input.bind(action, binding)` adds a binding to an action. An action can have any number of bindings: a button is held while any of them is, and an axis takes the value of the binding pushed furthest.

```rust
input.bind(jump, Key::Space);
input.bind(jump, GamepadButton::South);
input.bind(movement, Axis2dBinding::WASD);
input.bind(movement, Stick::Left);
input.bind(zoom, GamepadAxis::RightY);
```

| Kind of action | Binding                                                                                                                               |
|----------------|---------------------------------------------------------------------------------------------------------------------------------------|
| Button         | `ButtonBinding`: a `Key`, a `MouseButton`, a `GamepadButton`, or a `GamepadAxis` pushed past half of its course in an `AxisDirection` |
| Axis           | `AxisBinding`: a `GamepadAxis`, or two `ButtonBinding`s, `negative` and `positive`                                                    |
| 2D axis        | `Axis2dBinding`: a `Stick`, or four `ButtonBinding`s, `up`, `down`, `left` and `right`. `WASD` and `ARROWS` are the usual four keys   |

Keys, mouse buttons, gamepad buttons, gamepad axes and sticks convert into the bindings that take them alone, so `bind` takes them directly. Keys are positions on the keyboard: `Key::W` is `Z` on a French AZERTY keyboard (see [`platform.md`](platform.md)).

- Sticks read `0.0` near their centre, and triggers near their rest position, inside a dead zone; beyond it, the value is rescaled to still reach `1.0`. The dead zone of a stick is round, so that its direction is kept.
- A gamepad axis bound to a button presses it past half of its course, and releases it once back below `0.4`, so that an axis resting near the middle does not press and release it again and again.
- Four buttons held two at a time give a diagonal of length `1.0`: moving diagonally is not faster.
- Every keyboard, mouse and gamepad drives the same actions: there is one player per machine.

## 3. Change the bindings while the game runs

The bindings can change at any time, for example from a menu where the player rebinds the controls:

| Method                          | Use                                                         |
|---------------------------------|-------------------------------------------------------------|
| `input.bindings(action)`        | The bindings of an action, in the order they were added     |
| `input.bind(action, binding)`   | Adds a binding. Adding one that the action has does nothing |
| `input.unbind(action, binding)` | Removes a binding, and returns whether the action had it    |
| `input.clear_bindings(action)`  | Removes every binding of an action                          |

The state of the actions follows: an action held through a binding that is removed is released, and an action bound to an input already held is pressed. Whether it is held changes at once; the press or the release shows in the next frame and in the next tick, so that neither clock misses it.

## 4. Update the input every frame

Once per frame, the game gives the events of the platform to the input, after collecting them (see [`platform.md`](platform.md)):

```rust
platform.poll_events(&mut events);
input.update(&events);
```

The events are applied one by one: a key pressed and released within the same frame is still seen. Repeats of a key held down are not presses.

The game loop of `fresnel_engine` updates the input and samples its ticks itself, and its systems read the actions through the `Actions` resource (see [`engine.md`](engine.md)).

## 5. Read the actions

The actions are read on two clocks.

**Once per frame**, for the presentation (camera, interface), with `input.frame()`. Its presses and releases are those since the previous frame:

```rust
let frame = input.frame();
if frame.just_pressed(jump) { /* ... */ }
let direction = frame.axis_2d(movement);
```

**Once per fixed tick**, for the simulation, with `input.sample_tick()`, called exactly once by each tick:

```rust
let tick = input.sample_tick();
if tick.just_pressed(jump) { /* ... */ }
```

The sample of a tick holds the presses and releases since the previous sample, so that a press shorter than a tick is never lost:

- when no tick runs during a frame, at a high frame rate, the presses and releases wait for the next tick;
- when several ticks run during one frame, to catch up, only the first sees them;
- whether a button is held, and the value of each axis, are those of the current frame.

`input.tick()` reads the last sample again, without taking a new one: the systems of a tick read it as many times as they need.

A button pressed and released between two reads is both "just pressed" and "just released", and not "pressed". The sample is a plain value, indexed by action: one byte per button, an `f32` per axis, two per 2D axis, so that the inputs of each tick can be sent over the network.

## 6. Test the crate

```
cargo test -p fresnel_input
```

The tests need no device: they build the events of the platform by hand, as SDL would send them, and check the state of the actions per frame and per tick. `GamepadId::from_raw` names the gamepads of these events.

What only real devices show is checked by hand with the example, which prints the actions of a small game as they change:

```
cargo run -p fresnel_input --example actions
```

`WASD`, the arrows or the left stick move; `Space` or the south button jump; the left mouse button or the right trigger attack. `Tab` swaps the jump between `Space` and `Enter`, to check rebinding while running. `Escape` or the close button quits.
