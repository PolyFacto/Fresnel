//! Opens a window and prints the events of the window, the keyboard, the mouse and the gamepads.
//!
//! Checks the platform by hand on a real display: run it with
//! `cargo run -p fresnel_platform --example window`, then resize the window, press keys, plug a
//! gamepad in and out. `Escape` or the close button quits. On Linux, `SDL_VIDEO_DRIVER=x11` or
//! `SDL_VIDEO_DRIVER=wayland` chooses the window system.

use fresnel_platform::{Event, Key, Platform, WindowConfig};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
/// The pause between two frames: about 60 frames per second, enough to print events.
const FRAME: std::time::Duration = std::time::Duration::from_millis(16);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut platform = Platform::new()?;
    let window = platform.create_window(&WindowConfig::new("fresnel_platform", WIDTH, HEIGHT))?;
    println!(
        "window {:?}: {:?}, {:?} pixels, density {}",
        window.id(),
        window.size(),
        window.size_in_pixels(),
        window.pixel_density()
    );
    println!(
        "window handle: {:?}",
        window.window_handle().map(|handle| handle.as_raw())
    );
    println!(
        "display handle: {:?}",
        window.display_handle().map(|handle| handle.as_raw())
    );

    let mut events = Vec::new();
    loop {
        platform.poll_events(&mut events);
        for event in &events {
            if !matches!(event, Event::MouseMoved { .. }) {
                println!("{event:?}");
            }
            if let Event::Quit
            | Event::CloseRequested { .. }
            | Event::KeyPressed {
                key: Key::Escape, ..
            } = event
            {
                return Ok(());
            }
        }
        std::thread::sleep(FRAME);
    }
}
