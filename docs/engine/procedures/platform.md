# Platform procedure

This document describes how to open a window and read the devices from the engine, through the `fresnel_platform` crate (see [`overview.md`](../design/overview.md)). It covers what building the crate needs, starting the platform, opening a window, reading the events of the window, the keyboard, the mouse and the gamepads, creating a `wgpu` surface on the window, and how to test the crate.

## 1. Build SDL3

SDL3 is built from its sources by the [`sdl3`](https://crates.io/crates/sdl3) crate and linked statically into the game: nothing is installed on the player's machine, and every machine runs the same version of SDL. The Steam runtime can still replace it with its own SDL, through the dynamic API of SDL.

Building it needs [CMake](https://cmake.org/) and a C compiler: on Windows, those of Visual Studio. The first build of SDL takes about a minute; Cargo keeps it for the next builds.

On Linux, SDL is built with the support of the window systems and devices whose headers are installed. Without them, it builds but cannot open a window on X11 or Wayland, or read the gamepads. On Ubuntu and Debian:

```
sudo apt-get install cmake libx11-dev libxext-dev libxrandr-dev libxcursor-dev libxfixes-dev \
  libxi-dev libxss-dev libxtst-dev libxkbcommon-dev libwayland-dev libdecor-0-dev \
  libdrm-dev libgbm-dev libegl-dev libgl-dev libgles-dev libudev-dev libdbus-1-dev \
  libibus-1.0-dev libusb-1.0-0-dev libasound2-dev libpulse-dev libpipewire-0.3-dev
```

The CI installs the same list (see [`ci.yml`](../../../.github/workflows/ci.yml)). Once headers are added, `cargo clean -p sdl3-sys` makes the next build of SDL use them.

## 2. Start the platform

The game creates one platform, on its main thread, and keeps it until it quits:

```rust
let mut platform = fresnel_platform::Platform::new()?;
```

SDL must stay on the thread that started it: the platform, its windows and its events are used from the main thread only. Dropping the platform stops SDL.

## 3. Open a window

```rust
let config = fresnel_platform::WindowConfig::new("My game", 1280, 720);
let mut window = platform.create_window(&config)?;
```

| Setting      | Use                                                                             |
|--------------|---------------------------------------------------------------------------------|
| `title`      | Shown in the title bar and the task bar                                         |
| `width`      | Width, in window coordinates                                                    |
| `height`     | Height, in window coordinates                                                   |
| `resizable`  | Whether the player can resize the window by dragging its borders. On by default |
| `fullscreen` | Whether the window covers the whole screen, without borders. Off by default     |

Window coordinates are those of the mouse. On Windows and X11 they are pixels, whatever the scale set in the system: a window of 1280×720 covers 1280×720 pixels, even on a screen scaled to 200 %. On Wayland, on a scaled screen, they differ from pixels. `window.size()` gives the size in window coordinates, `window.size_in_pixels()` the size of the drawable area in pixels, and `window.pixel_density()` how many pixels one window coordinate covers: always `1.0` on Windows and X11.

`window.set_size()`, `window.set_fullscreen()` and `window.set_title()` change the window. Dropping the window closes it.

## 4. Read the events

Once per frame, the game collects the events received since the previous frame into a vector that it keeps from frame to frame, so that collecting them does not allocate:

```rust
let mut events = Vec::new();
loop {
    platform.poll_events(&mut events);
    for event in &events {
        match event {
            Event::Quit | Event::CloseRequested { .. } => return Ok(()),
            Event::Resized { width, height, .. } => resize_surface(*width, *height),
            _ => {}
        }
    }
}
```

| Event                                           | When                                                                                        |
|-------------------------------------------------|---------------------------------------------------------------------------------------------|
| `Quit`                                          | The system asks the game to quit, or the last window was closed                             |
| `CloseRequested`                                | The player clicked the close button of a window, or pressed `Alt+F4`: the game drops it     |
| `Resized`                                       | The drawable area of a window changed size, in pixels: the surface is resized to match      |
| `FocusGained`, `FocusLost`                      | A window gained or lost the keyboard. On losing it, each key held down gets a `KeyReleased` |
| `KeyPressed`, `KeyReleased`                     | A key was pressed, repeated while held down (`repeat`), or released                         |
| `MouseMoved`                                    | The mouse moved: its position and its movement, in window coordinates                       |
| `MouseButtonPressed`, `MouseButtonReleased`     | A button of the mouse was pressed or released, with the position of the mouse               |
| `MouseWheel`                                    | The wheel turned: `dy` is positive away from the player, whatever the scrolling setting     |
| `GamepadAdded`                                  | A gamepad was plugged in, or was already plugged in at start, with its kind                 |
| `GamepadRemoved`                                | A gamepad was unplugged                                                                     |
| `GamepadButtonPressed`, `GamepadButtonReleased` | A button of a gamepad was pressed or released                                               |
| `GamepadAxisMoved`                              | A stick moved, from `-1.0` to `1.0`, or a trigger, from `0.0` to `1.0`                      |

The game rarely reads these events itself: `fresnel_input` turns them into actions (see [`input.md`](input.md)).

### Keys

A `Key` is a position on the keyboard, named after a US QWERTY keyboard, not the character it types: `Key::W` is the key above `Key::S` on every layout, `Z` on a French AZERTY keyboard. Default bindings therefore fall under the same fingers on every layout. The keys the engine does not know, such as the media keys, give no event.

### Gamepads

Every gamepad SDL knows is read natively, without Steam: Xbox 360, Xbox One and Xbox Series controllers, `DualShock` 3 and 4, `DualSense`, and many others. Their buttons are mapped on the same layout:

- The face buttons are named after their position: `South` is `A` on Xbox and `Cross` on PlayStation, `East` is `B` and `Circle`, `West` is `X` and `Square`, `North` is `Y` and `Triangle`.
- `GamepadAdded` gives the `GamepadKind` of the gamepad, `Xbox`, `PlayStation` or `Other`, to show the right button names and icons.
- A `GamepadId` names a gamepad while it stays plugged in: once unplugged and plugged in again, it gets a new one. `GamepadId::from_raw` builds one without a device, to make gamepad events in tests.

## 5. Create a wgpu surface

`Window` implements `HasWindowHandle` and `HasDisplayHandle` of [`raw-window-handle`](https://crates.io/crates/raw-window-handle), which `wgpu` takes to create a surface. A window cannot be sent to another thread, and the surface must be dropped before the window. With a window system that has no native window, such as the offscreen driver of the tests, the handles are not available. The renderer of the engine creates its surface this way (see [`render.md`](render.md)).

## 6. Test the crate

```
cargo test -p fresnel_platform
```

The tests need no display: they run SDL with its offscreen video driver, which opens windows in memory, and plug in virtual gamepads. SDL must stay on the thread that started it, so the test `tests/platform.rs` has its own `main` instead of the test harness: its tests run one after the other, on the main thread. It also checks that SDL was built with the window systems of the platform: Windows, or X11 and Wayland on Linux.

What only a real display and real devices show is checked by hand with the example, which prints every event:

```
cargo run -p fresnel_platform --example window
```

On Linux, `SDL_VIDEO_DRIVER=x11` or `SDL_VIDEO_DRIVER=wayland` chooses the window system. `Escape` or the close button quits.
