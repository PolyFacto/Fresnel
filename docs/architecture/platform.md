# Platform

> Crate `fresnel_platform`. Decisions: [ADR 0019](../decisions/0019-main-loop.md),
> [ADR 0023](../decisions/0023-window-and-windowed-runner.md),
> [ADR 0024](../decisions/0024-gpu-device-surface-and-frame-pacing.md).

## Goals

- A game opens its window with one call and gets what every PC game is expected to do: resizing, scale factors,
  fullscreen, minimizing, closing.
- The app runs one frame per displayed frame, with the frame's real duration: its simulation keeps its fixed
  timestep whatever the frame rate.
- The window draws: the runner owns the window's renderer ([rendering.md](rendering.md#gpu-device-and-surface)),
  paced by VSync and a frame rate limit the game can change while it runs.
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
| `pacing` | VSync and frame rate limit at startup (`FramePacing`) | VSync on, no limit |

`run` must be called from the main thread, once per process. It returns `Error::EventLoop` when the OS event
loop cannot run (no display server on Linux), `Error::Window` when the window cannot be created, `Error::Render`
when no GPU can draw into it or the GPU is lost, and `Error::Frame` when a frame of the app fails (the window is
closed after it).

### What the presentation reads

| Resource | Gives |
|---|---|
| `LastFrameProfile` | With the `profiling` feature: `profile()`, what the profiler measured during the previous frame (zones of every thread, counters such as `render.sprites`), refilled by the runner after each frame |
| `WindowState` | `width()`, `height()`: drawable size in physical pixels; `scale_factor()`: physical pixels per logical pixel (1.5 at 150 %); `mode()`; `is_visible()`: `false` while minimized or occluded. Where the cursor is, the player's actions tell: `Actions::cursor()` ([input.md](input.md)) |

### What the presentation changes

| Resource | Changes |
|---|---|
| `FramePacing` | `is_vsync_enabled`; `max_frame_rate`: the most frames per second while visible, or `None`. Applied after the frame that changed it, and logged |

The world holds them before the first frame. `run` also adds the renderer's presentation systems after the
game's (`fresnel_render::add_render_systems`, [rendering.md](rendering.md#sprites)): games draw sprites without
adding any system. Simulation systems never read these resources
([coding conventions](../process/coding-conventions.md#simulation-rules-multiplayer-and-replays)).

### What the window does on its own

| Event | Behavior |
|---|---|
| Resize | `WindowState` takes the new size |
| Move to a monitor of another scale factor | `WindowState` takes the new scale factor (and the new size the OS gives) |
| Alt+Enter (either Enter key) | Toggles windowed and borderless fullscreen on the monitor the window is on; key repeat ignored |
| F3 | With the `profiling` feature: shows or hides the profiling overlay ([profiling.md](profiling.md#overlay)); key repeat ignored |
| F4 | With the `dev` feature: shows the next debug view, a layer of the G-buffer ([rendering.md](rendering.md#debug-view)); key repeat ignored |
| Minimize, occlusion | `is_visible()` turns `false`; frames keep running at a 60 Hz pace |
| Cursor moves over the window, or leaves it | Reported to the game's `Actions`, if it has some: `cursor()` follows, and a move makes the keyboard and mouse the last device ([input.md](input.md)) |
| Key or mouse button goes down or up | Reported to the game's `Actions`, if it has some ([input.md](input.md)); the presses of Alt+Enter and, in profiled builds, F3, and in development builds, F4, are not; a press makes the keyboard and mouse the last device |
| Gamepad plugged in or out, button or stick moved | With the `dev` feature: logged, and reported to `Actions` before the next frame ([input.md](input.md#gamepads)) |
| Focus lost | Every button held is released in `Actions`: the window will not hear them go up; gamepads are ignored until the focus comes back |
| Close | The loop stops after the current frame; `run` returns |

Pausing the game when the window is minimized or loses focus is the game's decision: in a multiplayer game,
the simulation must never stop.

### Hosts

`run` hosts the game: each frame, the renderer draws the world. `run_hosted(app, jobs, settings, host)` takes another
`Host` instead, the editor's ([ADR 0065](../decisions/0065-editor-architecture.md),
[ADR 0068](../decisions/0068-play-mode-in-an-app-of-its-own.md)):

| `Host` method | Called |
|---|---|
| `open(window, renderer)` | Once the window and its renderer exist, before the first frame |
| `window_event(window, event) -> bool` | For each window event, before the runner; `true` when the host used it |
| `close_requested() -> bool` | When the player or the system asks to close the window; `false` keeps it open (the editor asks about unsaved changes first, then closes it from `render`). `true` by default |
| `game_area() -> Option<GameArea>` | Where the game shows in the window, in physical pixels: the game's `WindowState` has its size, the cursor is measured from its corner. `None`, the whole window, by default |
| `game_time(real) -> Duration` | Before each frame: the game's time in a frame that lasted `real` (the editor pauses, steps, slows down). `real` by default |
| `render(app, renderer) -> HostFlow` | Each visible frame, after the app's frame, to draw it; `HostFlow::Exit` closes the window. The host may put another app in `app` (the editor's Play) |

An event the host used (a click on a panel, a key typed in a field) goes no further: neither the game's `Actions`
nor the shortcuts see it. Resizing, scale factor, occlusion, modifiers, focus and closing are always handled by the
runner, used or not; closing only if the host agrees.

The runner runs whichever app the host leaves in `app`, and gives it before each frame what `run` gives a game,
unless it has it: the renderer's presentation systems, `WindowState` (as the game sees it, the game area's size),
`FramePacing`, `LastFrameProfile`. Window changes reach the app at its next frame, this way.

### Features

| Feature | Gives |
|---|---|
| `profiling` | The event, frame limiter and gamepad zones, the app's and the renderer's, `LastFrameProfile`, and the profiling overlay on F3 |
| `dev` | Development builds only: gamepads through `gilrs` ([input.md](input.md#gamepads)), hot reload of the content through `fresnel_render`'s (the `ContentWatcher`, [assets.md](assets.md#hot-reload)), and the renderer's debug view on F4 ([rendering.md](rendering.md#debug-view)). Needs libudev to build on Linux (`sudo apt install libudev-dev`) |

## How it works

`run` creates the `winit` event loop and hands it a runner, which owns nothing of the game: it borrows the app
and the job system.

- **Window creation**: when the loop starts (`resumed`), with the settings' title, logical size and mode. The
  runner reads back the size and scale factor the OS actually gave, inserts `WindowState`, and logs them.
- **Window and renderer**: the window is shared (`Arc`) with the renderer, whose surface must not outlive it. A
  window event that changes the state also resizes the renderer (nothing happens if the size did not change).
- **Visible frames**: each pass of the loop (`about_to_wait`) asks for a redraw; the redraw waits for the frame
  limiter, runs the app's frame, applies a change of `FramePacing`, then renders. With VSync on, acquiring the
  next image paces the loop to the display.
- **Frame limiter**: waits *before* the frame starts, so the frame shows the freshest game state. The next frame
  starts one interval after the previous one, or at once if that time has passed (a slow frame is not followed by
  a burst). It sleeps until 1 ms before the deadline, then spins while yielding the core: the OS may wake a
  sleeping thread that late.
- **Hidden frames**: a hidden window may never get a redraw, so the runner runs the frame from the loop itself,
  then sleeps until 1/60 s later. Hidden means a size of zero (Windows reports a minimized window that way) or
  an occlusion event.
- **Frame duration**: the real time since the previous frame, measured with the monotonic clock; the first frame
  lasts zero. Long stalls (a window grabbed or maximized on Windows, a debugger break, a slow load) reach the app as one long frame, which
  its spiral-of-death clamp turns into at most 8 ticks.
- **Window state**: the runner keeps its own copy, changes it on each event and replaces the resource then.
  Window events are rare, or small (a cursor move, a few bytes): nothing is written per frame otherwise.
- **Errors**: a failed frame stops the loop; `run` returns the error after the window is gone.

## Profiling

| Name | Kind | Meaning |
|---|---|---|
| `platform.event` | Zone | Handling one window event (redraws excluded: the frame has its own zones) |
| `platform.events` | Counter | Window events handled |
| `platform.frame_limit` | Zone | Waiting for the frame limiter |
| `platform.gamepads` | Zone | With the `dev` feature: polling the gamepads and reporting their events, before each frame |

With `profiling`, the runner also collects the frame profile after each frame into the `LastFrameProfile`
resource, which keeps the profiler's buffers bounded and lets the presentation of the next frame read it (the
sprite demo logs the renderer's counters), then gives it to the renderer's profiling overlay with the frame's
duration ([profiling.md](profiling.md#overlay)).

## Verification

- Unit tests: frame durations (first frame, measured laps, a clock going backwards), visibility (minimized,
  zero height, occluded, restored), the Alt+Enter shortcut (either Enter key, without Alt, release, repeat,
  other keys), mode toggling, the frame limiter's deadlines (no limit, first frame, steady rate without drift, slow
  frame without burst, limit removed), the F3 shortcut of the profiling overlay and the F4 shortcut of the debug view (press only, repeat, other keys).
- Opening a real window is not tested in CI: Linux runners have no display, and the event loop must own the
  main thread. The demo covers it, on Windows and on Linux.
- Demo: `cargo run -p fresnel_platform --example window [--features profiling]`. The window is cleared to a
  slowly changing color. Once per second it logs the frames and ticks run and the window's state; ticks stay at
  60 per second whatever the frame rate, including while the window is minimized. Every 5 seconds it switches to
  the next pacing (VSync on; off without limit; off at most 144 FPS; on at most 30 FPS): the frame rate logged
  must follow. `FRESNEL_GPU_BACKEND=vulkan` or `dx12` picks the graphics API.
- Input demo (`--example input --features dev`, [input.md](input.md#verification)): keys, mouse buttons and
  gamepads reach the game's actions at every frame pacing, the cursor too (each click leaves a cross under it), and none stays held after the window loses the focus
  or a gamepad is unplugged.
- Camera demo (`--example camera`, [rendering.md](rendering.md#verification)): the cursor position, converted to
  the world, must land exactly under the cursor at every window size.

## Limits

- With VSync off and no limit, the loop runs as fast as the GPU presents, on one core.
- Wayland cannot tell a client its window is minimized: there, a minimized window still counts as visible.
- On Windows, grabbing the title bar or a border, and the maximize animation, block the loop for a few hundred
  milliseconds: the clamp drops the ticks beyond 8 (about 0.1 s of game each time, with a warning), and the game
  pauses briefly while the player handles the window. Running the simulation on another thread than the window
  would avoid it; not worth it until a game suffers from it.
- No exclusive fullscreen; Alt+Enter cannot be rebound; no way yet for the game to switch modes from a settings
  menu (with the first settings menu).
- Gamepads in development builds only (`dev` feature): [input.md](input.md#gamepads).
