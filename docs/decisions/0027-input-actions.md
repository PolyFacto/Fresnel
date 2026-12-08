# 0027 — Input actions: an input schedule before each tick, presses counted per phase, physical keys

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
M2 needs keyboard and mouse input for games ([issue #36](https://github.com/PolyFacto/Fresnel/issues/36)).
[ADR 0012](0012-multiplayer-ready-architecture.md) already says gameplay never reads raw input: the simulation
consumes commands, which [ADR 0019](0019-main-loop.md) made a resource per command type, `InputCommands<C>`,
filled with `App::send_input`. What turns key presses into commands, and when, was left open.

The simulation runs at a fixed timestep: a frame runs 0, 1 or several ticks. The usual engine model, where
"just pressed" lasts one frame, then breaks: on a fast display, a press made in frames that run no tick is
cleared before any tick sees it, and the player's input is lost; on a slow display, a frame of two ticks shows
the same press to both, and the action happens twice. Commands sent once per frame have the same flaw for held
buttons: at 30 FPS, a direction sent once per frame moves the player in one tick out of two.

## Decision
- **A new crate, `fresnel_input`**, on the presentation side: the `Actions` resource, `Bindings`, and action names
  (`ButtonAction`, `AxisAction`). It depends on `fresnel_app` and on `winit` for its key and mouse button types,
  re-exported (`KeyCode`, `MouseButton`): games never name `winit`. `fresnel_platform` depends on it and reports
  its window's buttons.
- **An input schedule in `App`**, run before each tick of a frame, never by `run_ticks`. Its systems read the
  actions and the cursor and `send` the commands of the tick about to run (`InputCommands::send`, public). Held
  buttons reach every tick; a frame with no tick runs no input schedule, so nothing is read before a tick can use
  it. `InputCommands` now holds the commands of the running tick and those of the next tick that runs, instead of
  commands stamped with a tick number.
- **Presses and releases are counted, not sampled**: each button action keeps running totals; each phase
  remembers the totals it saw last. `just_pressed` answers "since the previous tick" in the input schedule and
  "since the previous frame" in the presentation, through the same call. The app tells phases apart with **phase
  hooks** (`App::add_phase_hook`): plain functions run before each run of the input schedule and before the
  presentation. `fresnel_input::add_actions` registers the one that starts a phase's count.
- **Actions are named by constants** (`ButtonAction::new("player.jump")`), like random streams: names are what
  binding files and scripts will use, and need no per-game enum boilerplate.
- **Bindings are data**: a list of (action, button) pairs, and (axis, four buttons) pairs. `Actions::set_bindings`
  replaces them while the game runs; buttons held through the change stay held, without a new press.
- **Physical keys** (`KeyCode`, where the key stands): bindings made on a QWERTY keyboard give the same hand
  positions on AZERTY.
- **Losing the focus releases every button**; key repeat is ignored (a held button is not pressed again).
- **The cursor stays in `WindowState`**, where the camera work put it: not duplicated in the input crate.

Details: [input.md](../architecture/input.md), [app.md](../architecture/app.md#input-schedule).

## Consequences
- A tap is never lost nor doubled, at 30 or 240 FPS; held directions move the player in every tick. The input
  latency is at most one tick plus a frame, as before.
- Games write the classic `is_pressed` / `just_pressed` / `just_released`, and get the right answer in gameplay
  and in menus without knowing about ticks.
- `App` gains a schedule and a hook list: three schedules to know about instead of two. A system reading input in
  the simulation schedule is still possible by mistake; the conventions forbid it, and `Actions` is not touched by
  `run_ticks`, so a replay or a server cannot depend on it.
- Commands are no longer stamped with a tick number in `InputCommands`. Networking will stamp commands received
  from clients with the tick they are meant for, and will revisit the storage then.
- `fresnel_input` depends on `winit`'s key enum. Binding files (M3) will store its names; replacing `winit` would
  mean mapping them.
- Rebinding drops the presses no phase has seen yet: a press made in the same frame as a rebinding can be lost.

## Rejected alternatives
- **"Just pressed" for one frame, as most engines do**: loses or doubles presses with a fixed timestep, as above.
- **Converting actions into commands once per frame**: held buttons reach only the first tick of a frame.
- **Clearing edges with systems at the end of the input schedule and the presentation**: works for the clearing,
  but the reads still need to know which phase they are in, and engine systems cannot be put before the game's in
  a schedule. A hook before each phase does both, without a system.
- **Two resources, one per phase**: the right one must be chosen by hand in every system; reading the frame one
  in the input schedule brings the lost-press bug back silently.
- **An engine-defined key enum**: duplicates `winit`'s 190 keys and the mapping between them, for no gain until a
  second backend for keyboards exists.
- **Actions as a game enum**: needs a trait implementation with indices per game, and still a name for files and
  scripts.
