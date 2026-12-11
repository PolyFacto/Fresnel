# Input

> Crate `fresnel_input`. Decisions: [ADR 0012](../decisions/0012-multiplayer-ready-architecture.md),
> [ADR 0027](../decisions/0027-input-actions.md), [ADR 0028](../decisions/0028-gamepads.md).

## Goals

- Keyboard and mouse.
- Gamepads: **Xbox** and **PlayStation 5** at minimum, through Steam.
- Players can rebind controls.
- A press is never lost nor seen twice, at any frame rate: the game reacts the same on a 30 Hz and a 240 Hz
  display.

## Usage

The game names its actions by constants, binds buttons to them, and turns them into its commands in the app's
**input schedule**, which runs before each tick:

```rust
const JUMP: ButtonAction = ButtonAction::new("player.jump");
const MOVE: AxisAction = AxisAction::new("player.move");

let key = ButtonInput::Key;
let mut bindings = Bindings::new();
bindings.bind_button(JUMP, key(KeyCode::Space));
bindings.bind_button(JUMP, ButtonInput::Mouse(MouseButton::Left));
bindings.bind_button(JUMP, ButtonInput::Gamepad(GamepadButton::South)); // A on Xbox, ✕ on PlayStation
bindings.bind_axis(MOVE, ButtonAxis {
    up: key(KeyCode::KeyW), down: key(KeyCode::KeyS), left: key(KeyCode::KeyA), right: key(KeyCode::KeyD),
});
bindings.bind_axis(MOVE, GamepadStick::Left);
fresnel_input::add_actions(&mut app, bindings);

fn send_commands(actions: Res<Actions>, mut player: ResMut<InputCommands<PlayerCommand>>) {
    if actions.just_pressed(JUMP) {
        player.send(PlayerCommand::Jump);
    }
    player.send(PlayerCommand::Move(actions.axis(MOVE)));
}
let (schedule, world) = app.input_mut();
let stage = schedule.add_stage("gameplay.input");
schedule.add_system(world, stage, "gameplay.send_commands", send_commands);
```

| `Actions` (resource) | Gives |
|---|---|
| `is_pressed(action)` | Whether one of the action's buttons at least is held |
| `just_pressed(action)` | Whether the action was pressed since the previous tick (input schedule) or the previous frame (presentation) |
| `just_released(action)` | Whether it was released, in the same time |
| `axis(action)` | The direction its buttons and sticks give, x right and y up, of length 1 at most (diagonals are not faster) |
| `cursor()` | Where the mouse's cursor is over the window, in physical pixels from its top-left corner, y down; `None` outside the window. The same in the input schedule and in the presentation |
| `last_device()` | The device the player used last: `KeyboardMouse`, or `Gamepad(kind)`, kind being `Xbox`, `PlayStation` or `Other`, to show the right button glyphs |
| `set_bindings(bindings)` | Replaces the bindings while the game runs: held buttons stay held, under their new actions |
| `press(input)`, `release(input)`, `set_stick(stick, direction)`, `set_cursor(position)`, `set_last_device(device)`, `release_all()`, `release_gamepads()` | Report the devices: the platform does it; a game may too (virtual buttons, tests) |

- **Actions, not keys**: gameplay reads actions, never raw buttons. The simulation reads neither: it receives
  the commands the input schedule sends ([coding conventions](../process/coding-conventions.md#simulation-rules-multiplayer-and-replays)).
- **Names**: an action is named by a constant, `area.what` by convention. The name is what bindings, and later
  binding files and scripts, refer to.
- **Bindings are data** (`Bindings`): an action may have several buttons, a button may make several actions.
  An action is pressed when its first button goes down and released when its last one goes up.
- **Physical keys**: `KeyCode::KeyW` is the key where W stands on a US keyboard, Z on a French one. Bindings
  made on one layout work on every layout, with the keys under the same fingers.
- **Gamepad buttons by their place**: `GamepadButton::South` is A on Xbox and ✕ on PlayStation; the same binding
  works on every gamepad ([Gamepads](#gamepads)).
- **Axes** are bound to four buttons (`ButtonAxis`) or to a stick (`GamepadStick`), as many as wanted: their
  directions add up, within a length of 1.
- **The cursor** is part of the player's input: `Actions::cursor()`, which the platform keeps up to date as the
  mouse moves ([platform.md](platform.md)), converted to the world by the camera
  ([rendering.md](rendering.md#camera)). Moving the mouse makes the keyboard and mouse the last device, as a
  press does: a game showing the gamepad's aim switches back to the mouse's as soon as the player touches it.

### Where to read actions

| Read in | `just_pressed` / `just_released` count since | Use |
|---|---|---|
| The input schedule (before each tick) | The previous tick | Gameplay: turning actions into commands |
| The presentation (once per frame) | The previous frame | Menus, rebinding screens, effects, settings |

The same call answers right in both places. A tap between two ticks reaches the next tick that runs, once; in
a frame that runs two ticks, the first sees the press and both see the button held.

**Scripts** read actions by name (`input.just_pressed("demo.reset")`, [scripting.md](scripting.md#input-time-side))
through `fresnel_app::ActionSnapshot`, every action's state at one moment: `add_actions` fills one before each tick,
sent to the simulation as a command (`InputCommands<ActionSnapshot>`), so that a replay plays the same, and another
before each frame's presentation, the `ActionSnapshot` resource. The input crate and the script crate do not depend
on each other.

### Aiming

How a game aims with the mouse and a gamepad, as the mini golf kit demo does it for the first game
([ADR 0055](../decisions/0055-first-game-mini-golf-in-the-dark.md)); the game will write the same in Luau once the
script API exposes it ([scripting.md](scripting.md)).

- **Actions for every control**: pulling with the mouse (`aim.drag`, left button), charging with a gamepad
  (`aim.charge`, A / ✕), cancelling (`aim.cancel`: right button, Escape, B / ○), the direction (`aim.direction`,
  the left stick). Rebindable like any other.
- **The cursor on the aim's level**: the point under the cursor is taken on the horizontal plane through the
  ball (`CameraView::screen_ray(cursor).intersect_plane(ball, Vec3::Z)`), not on the course under the cursor:
  over a rail or a slope beside the ball, the aim would jump.
- **Mouse**: a press near the ball starts pulling; the shot leaves away from the cursor, as strong as the
  cursor is far, like a slingshot; releasing shoots, and releasing too close to the ball cancels.
- **Gamepad**: the stick turns the aim, which stays where it was left. A screen direction becomes a ground
  direction through the camera (the point a hundred pixels from the ball in the stick's direction, on the ball's
  level), so that the aim goes where the stick points on the screen, foreshortening included. Holding the charge
  button makes the strength rise to the strongest shot and fall back, again and again; releasing shoots.
- **The shot is a command** (`InputCommands`, [app.md](app.md#input-schedule)): a direction and a strength,
  sent by the input schedule when the button is released, received by the next tick. The simulation keeps it,
  so it can be replayed: sent again from the same place, the ball comes to rest at the same point, bit for bit
  ([physics.md](physics.md#determinism-rules)).
- **The aim drawn** glows: sprites made in code with an `emission_nits` ([rendering.md](rendering.md#sprites))
  read on the darkest course, and the course's rails hide them as they hide the ball.
- **The aim bends off the rails**, as the ball will: a sphere of the ball's radius walks the aimed direction in
  1 cm steps over the static world (`sweep_sphere`), climbing and running down slopes up to 45°; anything steeper
  it runs into (a rail, a post, the back of a kicker) reflects its direction about the hit's normal, flattened to
  the ground, as many times as the aim's length holds. Over a steeper drop (the cup, the far side of a kicker) it
  keeps its height: the aim passes over the cup instead of bouncing inside it. A geometric path, not the physics'
  prediction: it shows the directions, not where the ball stops.

## How it works

### Presses are counted, not sampled

Engines usually keep "just pressed" for one frame. With a fixed timestep, that loses presses on fast displays
(frames that run no tick clear them before any tick sees them) and doubles them on slow ones (a frame of two
ticks shows them to both). Here, each button action counts its presses and releases as they happen; each phase
remembers the counts it saw last, and sees an edge when they changed since:

| Display | What happens to a tap |
|---|---|
| 240 Hz (4 frames per tick) | Pressed and released in frames without a tick: the next tick sees `just_pressed` and `just_released`, the presentation of the frame it happened in sees them too, once |
| 60 Hz | The tick of the next frame sees it |
| 30 Hz (2 ticks per frame) | The first tick of the next frame sees it, the second does not |

Phases are told apart by the app: before each run of the input schedule and before the presentation, it calls
its phase hooks (`App::add_phase_hook`), and `add_actions` adds the one that starts a new count for that phase
([app.md](app.md#input-schedule)). Nothing is cleared at the end of a frame.

### Buttons

- `fresnel_platform` reports each key and mouse button that goes down or up ([platform.md](platform.md)).
  Key repeat is ignored: a button already held is not pressed again.
- When the window loses the focus, every button is released: the window would not hear them go up, and keys
  would stay stuck.
- Each action knows how many of its bound buttons are held; each binding points to its action's state, found
  once when the bindings are set: a button event goes through the bindings once. Nothing is allocated per event
  once as many buttons have been held at once.
- Axes are computed when read, from the held buttons and the sticks' directions: they have no edges.

### Gamepads

| Backend | Builds | Status |
|---|---|---|
| `gilrs` | Development: `fresnel_platform`'s `dev` feature | Done |
| Steam Input | Steam builds: Xbox, PS4/PS5, Switch Pro, Steam Deck, the player's bindings and dead zones, the right glyphs | With the Steam integration |

Release builds contain no gamepad code until Steam Input comes. If a game is ever sold outside Steam, this choice
must be revisited ([ADR 0003](../decisions/0003-dependency-policy.md)).

- **Buttons** (`GamepadButton`): `South`, `East`, `West`, `North` (A, B, X, Y on Xbox; ✕, ○, □, △ on
  PlayStation), `LeftBumper`, `RightBumper` (LB/RB, L1/R1), `LeftTrigger`, `RightTrigger` (LT/RT, L2/R2, pressed
  most of the way), `Select` (View, Create), `Start` (Menu, Options), `LeftStickPress`, `RightStickPress`, and
  the directional pad (`DPadUp`, `DPadDown`, `DPadLeft`, `DPadRight`). The system buttons (Xbox, PS) are the
  OS's and Steam's: never reported.
- **Sticks** (`GamepadStick::Left`, `Right`): reported by the backend past their dead zone, which it owns
  (Steam Input applies the player's). The gilrs backend applies a radial dead zone of 20 % of the travel: within
  it, the stick is centered; past it, the direction grows from zero at its edge to 1 at the full travel, so the
  player keeps fine control just past it.
- **One player**: every gamepad drives the same actions. Plugged in before the run or during it, a gamepad is
  logged (`gamepad found`, `gamepad connected`, with its name and family); unplugged, every gamepad button is
  released and the sticks are centered.
- **Last device**: pressing a key or a mouse button makes it `KeyboardMouse`; pressing a gamepad button or
  pushing a stick past its dead zone makes it that gamepad's family, told by its USB vendor id (Microsoft: `Xbox`,
  Sony: `PlayStation`, others: `Other`).
- **Focus**: while the window does not have it, gamepad buttons and sticks are ignored, as the keyboard is.
- **gilrs**: polled before each frame. Its own filters are off, so that the dead zone is the same on every system;
  only the one turning a directional pad reported as two axes into four buttons is kept. On Windows it reads
  through Windows.Gaming.Input (Xbox and PlayStation controllers; XInput would read Xbox ones only), on Linux
  through evdev, which needs libudev to build (`libudev-dev`). If the system refuses, the game runs on without
  gamepads, with a warning.

## Profiling

Input costs a few comparisons per button event and per phase: it has no zone of its own. Button events are
measured in `platform.event`, polling the gamepads in `platform.gamepads`, the input schedule in `app.input`
([app.md](app.md#profiling)).

## Verification

- Unit tests of `Actions`: pressed, held, released; a tap between two ticks seen by one tick only; each phase
  seeing a press once; key repeat; an action with two buttons; a button bound to two actions; releasing a button
  not held; releasing everything, sticks included; releasing the gamepads alone; rebinding with a button held;
  gamepad buttons; axes (diagonals, two bindings held, a stick, a stick and buttons together, unbound actions and
  sticks); the cursor; the last device.
- Unit tests of the gilrs backend (`--features dev`): the dead zone (centered within it, growing from zero past
  it, 1 at the full travel, direction kept within 1 on a square travel), gamepad families by vendor, gilrs'
  buttons and axes as the engine's.
- Integration tests (`tests/frames.rs`), through real frames of the app: a tap in frames that run no tick reaches
  the next tick once; frames of two ticks see a held button in every tick and its press in one; a release waits
  for the next tick.
- Demo: `cargo run -p fresnel_platform --example input --features dev`. W, A, S, D (Z, Q, S, D in French), the
  left stick or the directional pad move a marker in the directions of the screen; each click leaves a cross under
  the cursor, each press of A / ✕ one under the marker, and logs one numbered line; F1 or Select switches the
  bindings to the arrows, right click, the right stick and B / ○ while the demo runs; F2 or Start switches the
  frame pacing (VSync, 30 FPS, 240 FPS). Each press must log exactly one line at every pacing. The demo logs the
  gamepads plugged in and out, and the device the player uses each time it changes. It must play the same with an
  Xbox and a PlayStation 5 controller, plugged in before or during the run; a stick pushed barely must not move
  the marker, pushed slightly must move it slowly.
- Aiming demo: the mini golf kit (`cargo run -p fresnel_platform --example minigolf_kit --features dev`,
  [physics.md](physics.md#tests)). Pulling the ball back with the mouse or aiming with the left stick and
  holding A / ✕ shows the aim's beads, longer and warmer the stronger the shot, bending off every rail they meet
  at the mirror angle, while aiming along the lane keeps them straight; releasing shoots the ball
  away; R or Y / △ replays the last shot, which must log that it came to rest at the same place, bit for bit.
- The mini golf hole (`--example minigolf_hole`) adds a camera following the ball, and looking around the hole while
  it rests: W, A, S, D or the arrows (physical keys: Z, Q, S, D on AZERTY), a middle button drag holding the ground
  under the cursor, the right stick; Space or the right stick's press brings the view back.

## Limits

- One local player: player identity comes with networking ([ADR 0012](../decisions/0012-multiplayer-ready-architecture.md)).
  Two gamepads held at once mix their buttons; unplugging one releases the other's.
- Gamepads in development builds only, until Steam Input. No analog triggers, no vibration, no gyroscope, no
  touchpad; the dead zone is not configurable (Steam Input will give players that setting).
- No button glyphs yet: they come with the game UI, which will read `last_device()`.
- No mouse wheel, no mouse motion (the distance moved, apart from where the cursor is), no hidden or captured
  cursor, no text input yet: the mini golf aims with the cursor's position; they come with the first game or UI
  that needs them (a camera turned with the mouse, a zoom, a text field).
- Bindings are built in code: loading and saving them as files comes with the asset pipeline (M3).
- A rebinding screen shows key names from `KeyCode`, which are the US layout's: showing the player's own layout
  comes with the game UI.
- Rebinding drops the presses and releases no phase has seen yet.
