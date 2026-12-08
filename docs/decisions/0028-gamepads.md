# 0028 — Gamepads: positional buttons, sticks as axes, gilrs in development builds

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
M2 needs gamepads during development ([issue #37](https://github.com/PolyFacto/Fresnel/issues/37)): Xbox and
PlayStation 5 controllers driving the same actions as the keyboard ([ADR 0027](0027-input-actions.md)).
[ADR 0003](0003-dependency-policy.md) already allows `gilrs` for development builds only: shipped games will read
gamepads through Steam Input, which brings the player's own bindings, dead zones and glyphs. The engine's input
types must outlive `gilrs`, and must not make the switch to Steam Input harder.

## Decision
- **Gamepad buttons are the engine's own** (`GamepadButton`, in `fresnel_input`), named by their **place**:
  `South` is A on Xbox and ✕ on PlayStation, `East` is B and ○. A binding works on every gamepad. Games never
  name `gilrs`. The system buttons (Xbox, PS) are not reported: the OS and Steam own them.
- **Triggers are buttons**, pressed most of the way (gilrs' threshold, 75 %). Their analog value is not read yet.
- **Sticks are a second kind of axis binding**: `Bindings::bind_axis` takes four buttons (`ButtonAxis`) or a
  stick (`GamepadStick`); existing calls are unchanged. A stick gives its direction as far as it is pushed; the
  directions of an action's bindings add up within a length of 1.
- **The backend applies the dead zone**, and reports sticks already past it (`Actions::set_stick`): `gilrs`
  needs one, Steam Input applies the player's own. The gilrs backend ignores the dead zone drivers report, which
  differs between systems, and applies a **radial dead zone of 20 %**, rescaled so that the direction grows from
  zero at its edge (fine control just past it) to 1 at the full travel.
- **One local player**: every gamepad drives the same actions. Disconnecting one releases every gamepad button
  and centers the sticks (`Actions::release_gamepads`).
- **The last device used** (`Actions::last_device`): the keyboard and mouse, or a gamepad of a family (`Xbox`,
  `PlayStation`, `Other`, told by the USB vendor id), reported by the platform when a button is pressed or a
  stick pushed past its dead zone. The game will choose its button glyphs from it.
- **The gilrs backend lives in `fresnel_platform`**, behind its `dev` feature (the name the coding conventions
  give development tooling). The runner polls it before each frame, logs gamepads found, connected and
  disconnected, and ignores the gamepads while the window does not have the focus, like the keyboard. If the
  system does not let `gilrs` read gamepads, the game runs on without them, with a warning.

Details: [input.md](../architecture/input.md#gamepads).

## Consequences
- A game binds the keyboard and the gamepad to the same actions, and plays with an Xbox or PlayStation
  controller plugged in before or during the run, in development builds.
- Release builds contain no gamepad code until Steam Input comes: a game cannot be shipped with gamepad support
  outside Steam without revisiting ADR 0003.
- Steam Input is action-based: its backend may report actions rather than buttons, and the gamepad bindings of a
  game would then live in Steam's configuration. `GamepadButton` stays useful for development builds, tests and
  glyphs.
- `fresnel_platform` with `dev` needs libudev to build on Linux (`libudev-dev`); CI installs it.
- Two gamepads held at once mix their buttons, and unplugging one releases the other's: acceptable for one
  player in development.
- The dead zone is not configurable yet: Steam Input will give players that setting.

## Rejected alternatives
- **Buttons named after one brand (A, B, X, Y)**: reads wrong for PlayStation players and for glyphs.
- **Re-exporting `gilrs`' types, as `winit`'s keys are**: `gilrs` is development-only; games would stop
  compiling in release builds.
- **gilrs' default filters, dead zone included**: the dead zone then depends on what each driver reports (none
  on some systems).
- **The dead zone in `Actions`**: Steam Input applies its own, configured by the player; applying another on top
  would shrink the stick's useful travel.
- **A separate resource for the gamepads' sticks**: gameplay would read two places; sticks are one more source
  of an axis action.
- **XInput on Windows (gilrs' `xinput` feature)**: reads Xbox controllers only; Windows.Gaming.Input also reads
  PlayStation ones.
