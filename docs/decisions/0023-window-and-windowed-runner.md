# 0023 — Window and windowed runner: `winit` 0.30, borderless fullscreen, frames while hidden

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
M2 (first pixels) needs a window, and a loop that runs the app's frames in it
([issue #32](https://github.com/PolyFacto/Fresnel/issues/32)). [ADR 0019](0019-main-loop.md) already put the
loop's logic in `fresnel_app` and left the platform crate to drive it, so that headless runs and a dedicated
server build without windowing. `winit` is on the allowlist ([ADR 0003](0003-dependency-policy.md)).

Choices left open: which `winit`, which fullscreen, how the player toggles it, and what frames do while the
window cannot be seen.

## Decision
- **A new crate, `fresnel_platform`**, on the presentation side: it depends on `fresnel_app`, never the reverse.
  `fresnel_platform::run(&mut app, &jobs, settings)` opens the window, runs `App::frame` once per displayed
  frame with the frame's measured duration, and returns when the window is closed.
- **`winit` 0.30**, the latest stable series (0.30.13). 0.31 is still in beta: its API may change again.
- **Borderless fullscreen only**: a borderless window covering the monitor. No exclusive fullscreen.
- **Alt+Enter toggles it**, handled by the platform itself, on either Enter key, ignoring key repeat. The window
  opens in the mode its settings give.
- **The presentation reads the window through a resource**, `WindowState`: size in physical pixels, scale
  factor, mode, visibility. The runner replaces it when the window changes, which is rare; it does not write it
  every frame.
- **Frames keep running while the window is hidden** (minimized, or reported occluded): the simulation keeps
  pace with real time, and `WindowState::is_visible` tells the presentation there is nothing to draw. Hidden
  frames run from the loop itself at a 60 Hz pace, without waiting for a redraw the OS may never send, and
  without spending a core.
- **Visible frames run on redraw requests**, asked for on every pass of the loop, which never sleeps: with a GPU
  surface, presenting the frame paces the loop to the display.

Details: [platform.md](../architecture/platform.md).

## Consequences
- A game opens its window with one call, and gets resizing, scale factors, Alt+Enter, minimizing and closing
  without writing anything.
- Pausing when the window is minimized or loses focus is a game decision, not the engine's: in a multiplayer
  game, the simulation must never stop.
- Until the GPU surface ([issue #33](https://github.com/PolyFacto/Fresnel/issues/33)), nothing paces visible
  frames: the demo runs about 20,000 empty frames per second and keeps one core busy. VSync and the frame
  limiter required by [ADR 0011](0011-hardware-targets.md) come with the surface's present modes.
- On Windows, the system blocks the loop for a few hundred milliseconds when the window is grabbed or
  maximized: the spiral-of-death clamp drops those ticks, and the game pauses briefly while the player handles
  the window, as most PC games do.
- Wayland cannot tell a client its window is minimized: there, a minimized window still counts as visible, and
  its frames are paced by the compositor once the surface presents them.
- Games cannot rebind Alt+Enter, nor switch modes from a settings menu yet: a way for the presentation to ask
  for a mode will come with the first settings menu.

## Rejected alternatives
- **`winit` 0.31 (beta)**: building the platform layer on an API still allowed to change.
- **Exclusive fullscreen**: changes the display mode (slow switches, windows rearranged on other monitors,
  alt-tab flicker) for a gain modern compositors no longer give; borderless is what players expect.
- **Pausing frames while minimized**: the simulation would stop, then the first frame after restoring would
  drop the missed ticks through the spiral-of-death clamp; a multiplayer game must not stop at all.
- **Running every visible frame from the loop's idle point**: `winit` documents redraw requests as the place to
  draw, and the OS also sends them when the window must be repainted (uncovered, resized); drawing elsewhere
  would draw twice or late in those cases.
