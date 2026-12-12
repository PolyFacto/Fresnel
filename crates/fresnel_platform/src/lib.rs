//! Platform layer of the Fresnel engine: the window, its events, and the windowed runner that drives an
//! [`App`] once per displayed frame (ADR 0019).
//!
//! [`run`] opens a window as [`WindowSettings`] describe, then runs the app's [`frame`](App::frame) once per
//! displayed frame with the frame's real duration, and renders it through the window's
//! [`Renderer`](fresnel_render::Renderer), until the window is closed. The app's simulation keeps its fixed
//! timestep; its presentation reads the window through the [`WindowState`] resource, and sets VSync and the
//! frame rate limit through the [`FramePacing`] resource. The window's keys, mouse buttons and cursor go to the
//! game's [`Actions`](fresnel_input::Actions), if it has some ([`fresnel_input::add_actions`]), and the gamepads'
//! with the `dev` feature.
//!
//! ```no_run
//! use fresnel_app::{App, AppSettings};
//! use fresnel_jobs::JobSystem;
//! use fresnel_platform::WindowSettings;
//!
//! let jobs = JobSystem::new()?;
//! let mut app = App::new(AppSettings::new(42));
//! // .. simulation and presentation systems ..
//! fresnel_platform::run(&mut app, &jobs, WindowSettings::new("My game"))?;
//! // The window was closed: the app is still there, to save the game.
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! The window answers on its own to what every PC game is expected to do: resizing, moving to a monitor of
//! another scale factor, Alt+Enter to toggle borderless fullscreen, minimizing (frames keep running so that
//! the simulation keeps pace, with nothing to draw), closing.
//!
//! `fresnel_app` does not depend on this crate: headless runs and a dedicated server build without windowing.
//!
//! # Features
//!
//! - `dev`, for development builds only: reads the gamepads through `gilrs` (Xbox, PlayStation and most others),
//!   plugged in before or during the run, and reports their buttons and sticks to the game's actions. Release
//!   builds will read them through Steam Input. On Linux, building it needs libudev (`libudev-dev`). F4 shows
//!   the renderer's next debug view: each layer of the G-buffer in turn, then the picture again.
//! - `profiling`: records a zone per window event handled (`platform.event`) and counts them
//!   (`platform.events`), records the frame limiter's wait (`platform.frame_limit`) and, with `dev`, the
//!   polling of the gamepads (`platform.gamepads`), enables the app's and the
//!   renderer's zones, and collects the frame profile after each frame into the `LastFrameProfile` resource,
//!   which the presentation reads, through `fresnel_core`'s profiling. F3 shows or hides the renderer's
//!   profiling overlay, which the runner gives each frame's profile.
//!
//! Design notes: `docs/architecture/platform.md`.

#![forbid(unsafe_code)]

mod clock;
mod error;
#[cfg(feature = "profiling")]
mod frame_profile;
#[cfg(feature = "dev")]
mod gamepads;
mod host;
mod pacing;
mod runner;
mod settings;
mod shortcut;
mod state;

use fresnel_app::App;
use fresnel_jobs::JobSystem;
use winit::event_loop::EventLoop;

pub use error::Error;
#[cfg(feature = "profiling")]
pub use frame_profile::LastFrameProfile;
pub use host::{GameArea, Host, HostFlow};
pub use pacing::FramePacing;
pub use settings::{WindowMode, WindowSettings};
pub use state::WindowState;

use crate::host::GameHost;
use crate::runner::Runner;

/// Opens a window as `settings` describe, and runs a frame of `app` on `jobs` per displayed frame until the
/// window is closed.
///
/// Each frame lasts the real time since the previous one; the app turns it into simulation ticks. Before the
/// first frame, `run` adds the renderer's presentation systems after the game's
/// ([`add_render_systems`](fresnel_render::add_render_systems)), and the world holds the [`WindowState`]
/// resource, kept up to date as the window changes, and the [`FramePacing`] resource, applied after each frame
/// that changes it. Keys and mouse buttons are reported to the [`Actions`](fresnel_input::Actions) resource, if
/// the world holds it, as they go down and up, the cursor as it moves, and so are the gamepads' buttons and sticks with the `dev` feature;
/// losing the focus releases them all. With the `profiling` feature, the world also holds `LastFrameProfile`,
/// refilled after each frame.
///
/// Call it from the main thread, once per process: the OS event loop cannot run elsewhere, nor twice.
///
/// # Errors
///
/// - [`Error::EventLoop`] if the OS event loop cannot be created (no display server, a second event loop in
///   the process) or fails.
/// - [`Error::Window`] if the OS refuses to create the window.
/// - [`Error::Render`] if no GPU can draw into the window, or if the GPU stops working: the window is closed.
/// - [`Error::Frame`] if a frame fails (see [`App::frame`]): the window is closed after it.
///
/// # Panics
///
/// If called from another thread than the main one (`winit` forbids it on every system, for portability), or
/// if a system panics (see [`App::frame`]).
pub fn run(app: &mut App, jobs: &JobSystem, settings: WindowSettings) -> Result<(), Error> {
    run_hosted(app, jobs, settings, &mut GameHost)
}

/// Runs `app` as [`run`] does, hosted by `host`: an editor, which sees the window's events before the game, draws
/// the frames, and may play the game in a part of the window, at its own pace, in an app of its own ([`Host`]).
///
/// # Errors
///
/// As [`run`]; [`Error::Render`] also when the host fails to draw a frame.
///
/// # Panics
///
/// As [`run`].
pub fn run_hosted<H: Host>(
    app: &mut App,
    jobs: &JobSystem,
    settings: WindowSettings,
    host: &mut H,
) -> Result<(), Error> {
    let event_loop = EventLoop::new().map_err(|source| Error::EventLoop { source })?;
    let mut runner = Runner::new(app, jobs, host, settings);
    event_loop
        .run_app(&mut runner)
        .map_err(|source| Error::EventLoop { source })?;
    runner.into_result()
}
