//! Window and devices of the Fresnel engine, through SDL3.
//!
//! A game creates one [`Platform`] on its main thread, opens a [`Window`] with it, and once per
//! frame collects the [`Event`]s of the window, the keyboard, the mouse and the gamepads. The
//! window gives what `wgpu` needs to create a surface on it, through the traits of
//! [`raw-window-handle`](https://crates.io/crates/raw-window-handle).
//!
//! SDL3 is built from its sources and linked statically: nothing has to be installed on the
//! player's machine. `PlayStation` and Xbox controllers are read natively, without Steam.
//!
//! How to open a window and read the devices is described in
//! `docs/engine/procedures/platform.md`.
//!
//! # Examples
//!
//! ```no_run
//! use fresnel_platform::{Event, Platform, WindowConfig};
//!
//! let mut platform = Platform::new()?;
//! let _window = platform.create_window(&WindowConfig::new("My game", 1280, 720))?;
//! let mut events = Vec::new();
//! 'frame: loop {
//!     platform.poll_events(&mut events);
//!     for event in &events {
//!         if let Event::CloseRequested { .. } | Event::Quit = event {
//!             break 'frame;
//!         }
//!     }
//! }
//! # Ok::<(), fresnel_platform::Error>(())
//! ```

mod error;
mod event;
mod gamepad;
mod keyboard;
mod mouse;
mod platform;
mod window;

pub use crate::error::Error;
pub use crate::event::Event;
pub use crate::gamepad::{GamepadAxis, GamepadButton, GamepadId, GamepadKind};
pub use crate::keyboard::Key;
pub use crate::mouse::MouseButton;
pub use crate::platform::Platform;
pub use crate::window::{Window, WindowConfig, WindowId};
