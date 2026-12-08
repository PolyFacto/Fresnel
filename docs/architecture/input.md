# Input

> Crate `fresnel_input`. Decisions: [ADR 0012](../decisions/0012-multiplayer-ready-architecture.md),
> [ADR 0027](../decisions/0027-input-actions.md).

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
bindings.bind_axis(MOVE, ButtonAxis {
    up: key(KeyCode::KeyW), down: key(KeyCode::KeyS), left: key(KeyCode::KeyA), right: key(KeyCode::KeyD),
});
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
| `axis(action)` | The direction its buttons give, x right and y up, of length 1 at most (diagonals are not faster) |
| `set_bindings(bindings)` | Replaces the bindings while the game runs: held buttons stay held, under their new actions |
| `press(input)`, `release(input)`, `release_all()` | Report buttons: the platform does it; a game may too (virtual buttons, tests) |

- **Actions, not keys**: gameplay reads actions, never raw buttons. The simulation reads neither: it receives
  the commands the input schedule sends ([coding conventions](../process/coding-conventions.md#simulation-rules-multiplayer-and-replays)).
- **Names**: an action is named by a constant, `area.what` by convention. The name is what bindings, and later
  binding files and scripts, refer to.
- **Bindings are data** (`Bindings`): an action may have several buttons, a button may make several actions.
  An action is pressed when its first button goes down and released when its last one goes up.
- **Physical keys**: `KeyCode::KeyW` is the key where W stands on a US keyboard, Z on a French one. Bindings
  made on one layout work on every layout, with the keys under the same fingers.
- **The cursor** is the window's: `WindowState::cursor_position()` ([platform.md](platform.md)), converted to the
  world by the camera ([rendering.md](rendering.md#camera)).

### Where to read actions

| Read in | `just_pressed` / `just_released` count since | Use |
|---|---|---|
| The input schedule (before each tick) | The previous tick | Gameplay: turning actions into commands |
| The presentation (once per frame) | The previous frame | Menus, rebinding screens, effects, settings |

The same call answers right in both places. A tap between two ticks reaches the next tick that runs, once; in
a frame that runs two ticks, the first sees the press and both see the button held.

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
- Axes are computed when read, from the held buttons: they have no edges.

## Profiling

Input costs a few comparisons per button event and per phase: it has no zone of its own. Button events are
measured in `platform.event`, the input schedule in `app.input` ([app.md](app.md#profiling)).

## Verification

- Unit tests of `Actions`: pressed, held, released; a tap between two ticks seen by one tick only; each phase
  seeing a press once; key repeat; an action with two buttons; a button bound to two actions; releasing a button
  not held; releasing everything; rebinding with a button held; axes (diagonals, two bindings held, unbound
  actions).
- Integration tests (`tests/frames.rs`), through real frames of the app: a tap in frames that run no tick reaches
  the next tick once; frames of two ticks see a held button in every tick and its press in one; a release waits
  for the next tick.
- Demo: `cargo run -p fresnel_platform --example input`. W, A, S, D (Z, Q, S, D in French) move a marker in the
  directions of the screen; each click leaves a cross under the cursor and logs one numbered line; F1 switches the
  bindings to the arrows and right click while the demo runs; F2 switches the frame pacing (VSync, 30 FPS,
  240 FPS). Each click must log exactly one line at every pacing.

## Gamepads (next)

- **Backends**:
  - keyboard and mouse: `winit` (done);
  - gamepads under Steam: **Steam Input** (Xbox, PS4/PS5, Switch Pro, Steam Deck, rebinding UI, correct button
    glyphs);
  - gamepads outside Steam: `gilrs`, **in development builds only**
    ([issue #37](https://github.com/PolyFacto/Fresnel/issues/37)). Release builds rely on Steam Input. If a game
    is ever sold outside Steam, this choice must be revisited.
- **Sticks** will be a second kind of axis binding.
- **Button glyphs**: the UI shows the right icon (A/✕) for the active device.

## Limits

- One local player: player identity comes with networking ([ADR 0012](../decisions/0012-multiplayer-ready-architecture.md)).
- No mouse wheel, no mouse motion, no text input yet: they come with the first game or UI that needs them.
- Bindings are built in code: loading and saving them as files comes with the asset pipeline (M3).
- A rebinding screen shows key names from `KeyCode`, which are the US layout's: showing the player's own layout
  comes with the game UI.
- Rebinding drops the presses and releases no phase has seen yet.
