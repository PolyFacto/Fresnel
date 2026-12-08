# Platform

> Crate `fresnel_platform`. Decisions: [ADR 0019](../decisions/0019-main-loop.md),
> [ADR 0023](../decisions/0023-window-and-windowed-runner.md).

## Goals

- A game opens its window with one call and gets what every PC game is expected to do: resizing, scale factors,
  fullscreen, minimizing, closing.
- The app runs one frame per displayed frame, with the frame's real duration: its simulation keeps its fixed
  timestep whatever the frame rate.
- `fresnel_app` never depends on this crate: headless runs and a dedicated server build without windowing.

## Usage

```rust
let jobs = JobSystem::new()?;
let mut app = App::new(AppSettings::new(seed));
// .. simulation and presentation systems ..
fresnel_platform::run(&mut app, &jobs, WindowSettings::new("My game"))?;
// The window was closed: the app is still there, to save the game.
```

| `WindowSettings` field | Meaning | Default |
|---|---|---|
| `title` | Title bar and task bar text: the game's name | (given) |
| `width`, `height` | Windowed size, in logical pixels (the OS multiplies them by the scale factor) | 1280 × 720 |
| `mode` | `Windowed` or `BorderlessFullscreen` at startup | `Windowed` |

`run` must be called from the main thread, once per process. It returns `Error::EventLoop` when the OS event
loop cannot run (no display server on Linux), `Error::Window` when the window cannot be created, and
`Error::Frame` when a frame of the app fails (the window is closed after it).

### What the presentation reads

| Resource | Gives |
|---|---|
| `WindowState` | `width()`, `height()`: drawable size in physical pixels; `scale_factor()`: physical pixels per logical pixel (1.5 at 150 %); `mode()`; `is_visible()`: `false` while minimized or occluded |

The world holds it before the first frame. Simulation systems never read it
([coding conventions](../process/coding-conventions.md#simulation-rules-multiplayer-and-replays)).

### What the window does on its own

| Event | Behavior |
|---|---|
| Resize | `WindowState` takes the new size |
| Move to a monitor of another scale factor | `WindowState` takes the new scale factor (and the new size the OS gives) |
| Alt+Enter (either Enter key) | Toggles windowed and borderless fullscreen on the monitor the window is on; key repeat ignored |
| Minimize, occlusion | `is_visible()` turns `false`; frames keep running at a 60 Hz pace |
| Close | The loop stops after the current frame; `run` returns |

Pausing the game when the window is minimized or loses focus is the game's decision: in a multiplayer game,
the simulation must never stop.

## How it works

`run` creates the `winit` event loop and hands it a runner, which owns nothing of the game: it borrows the app
and the job system.

- **Window creation**: when the loop starts (`resumed`), with the settings' title, logical size and mode. The
  runner reads back the size and scale factor the OS actually gave, inserts `WindowState`, and logs them.
- **Visible frames**: each pass of the loop (`about_to_wait`) asks for a redraw; the redraw runs a frame. The
  loop never sleeps: once the GPU surface exists, presenting the frame paces the loop to the display
  ([issue #33](https://github.com/PolyFacto/Fresnel/issues/33)).
- **Hidden frames**: a hidden window may never get a redraw, so the runner runs the frame from the loop itself,
  then sleeps until 1/60 s later. Hidden means a size of zero (Windows reports a minimized window that way) or
  an occlusion event.
- **Frame duration**: the real time since the previous frame, measured with the monotonic clock; the first frame
  lasts zero. Long stalls (a window grabbed or maximized on Windows, a debugger break, a slow load) reach the app as one long frame, which
  its spiral-of-death clamp turns into at most 8 ticks.
- **Window state**: the runner keeps its own copy, changes it on each event and replaces the resource then.
  Window events are rare: nothing is written per frame.
- **Errors**: a failed frame stops the loop; `run` returns the error after the window is gone.

## Profiling

| Name | Kind | Meaning |
|---|---|---|
| `platform.event` | Zone | Handling one window event (redraws excluded: the frame has its own zones) |
| `platform.events` | Counter | Window events handled |

With `profiling`, the runner also collects the frame profile after each frame, so that the profiler's buffers
stay bounded. The profiling overlay ([issue #39](https://github.com/PolyFacto/Fresnel/issues/39)) will show it.

## Verification

- Unit tests: frame durations (first frame, measured laps, a clock going backwards), visibility (minimized,
  zero height, occluded, restored), the Alt+Enter shortcut (either Enter key, without Alt, release, repeat,
  other keys), mode toggling.
- Opening a real window is not tested in CI: Linux runners have no display, and the event loop must own the
  main thread. The demo covers it, on Windows and on Linux.
- Demo: `cargo run -p fresnel_platform --example window [--features profiling]`. Once per second it logs the
  frames and ticks run and the window's state; ticks stay at 60 per second whatever the frame rate, including
  while the window is minimized.

## Limits

- Until the GPU surface, nothing paces visible frames: the demo runs about 20,000 empty frames per second on
  one core. VSync and the frame limiter ([ADR 0011](../decisions/0011-hardware-targets.md)) come with the
  surface's present modes.
- Wayland cannot tell a client its window is minimized: there, a minimized window still counts as visible.
- On Windows, grabbing the title bar or a border, and the maximize animation, block the loop for a few hundred
  milliseconds: the clamp drops the ticks beyond 8 (about 0.1 s of game each time, with a warning), and the game
  pauses briefly while the player handles the window. Running the simulation on another thread than the window
  would avoid it; not worth it until a game suffers from it.
- No exclusive fullscreen; Alt+Enter cannot be rebound; no way yet for the game to switch modes from a settings
  menu (with the first settings menu).
- Keyboard, mouse and gamepad input for the game: [input.md](input.md) (M2).
