//! The windowed runner: answers the window's events and runs one frame of the app per displayed frame.

use std::time::{Duration, Instant};

use fresnel_app::App;
#[cfg(feature = "profiling")]
use fresnel_core::profile::{FrameProfile, collect_frame};
use fresnel_core::{debug, info, profile_count, profile_scope};
use fresnel_jobs::JobSystem;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::error::OsError;
use winit::event::{KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::{Window, WindowId};

use crate::clock::FrameClock;
use crate::error::Error;
use crate::settings::WindowSettings;
use crate::shortcut::is_fullscreen_toggle;
use crate::state::WindowState;

/// Time between two frames while the window is hidden, in which case nothing is drawn and nothing waits for
/// the display: a 60 Hz pace, enough for the simulation to keep up with real time without spending a core.
const HIDDEN_FRAME_INTERVAL: Duration = Duration::from_nanos(16_666_667);

/// The window and what the presentation knows of it.
struct OpenWindow {
    window: Window,
    state: WindowState,
}

/// Drives an [`App`] from the window's event loop.
///
/// While the window is visible, the loop never sleeps: each pass asks for a redraw, and the redraw runs a
/// frame (with a GPU surface, presenting the frame will pace the loop to the display). While it is hidden,
/// frames run every [`HIDDEN_FRAME_INTERVAL`] instead, so that the simulation keeps pace with real time.
pub(crate) struct Runner<'a> {
    app: &'a mut App,
    jobs: &'a JobSystem,
    settings: WindowSettings,
    window: Option<OpenWindow>,
    clock: FrameClock,
    is_alt_held: bool,
    error: Option<Error>,
    /// The profile of the last frame, collected after each frame so that the profiler's buffers do not grow
    /// while nothing reads them; the profiling overlay (#39) will show it.
    #[cfg(feature = "profiling")]
    profile: FrameProfile,
}

impl<'a> Runner<'a> {
    pub(crate) fn new(app: &'a mut App, jobs: &'a JobSystem, settings: WindowSettings) -> Self {
        Self {
            app,
            jobs,
            settings,
            window: None,
            clock: FrameClock::new(),
            is_alt_held: false,
            error: None,
            #[cfg(feature = "profiling")]
            profile: FrameProfile::new(),
        }
    }

    /// How the run ended, once the event loop has returned.
    pub(crate) fn into_result(self) -> Result<(), Error> {
        self.error.map_or(Ok(()), Err)
    }

    /// Stops the event loop with `error`, which [`into_result`](Self::into_result) returns.
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: Error) {
        self.error = Some(error);
        event_loop.exit();
    }

    fn run_frame(&mut self, event_loop: &ActiveEventLoop) {
        if self.error.is_some() {
            return;
        }
        let elapsed = self.clock.lap(Instant::now());
        match self.app.frame(elapsed, self.jobs) {
            Ok(_) => {
                #[cfg(feature = "profiling")]
                collect_frame(&mut self.profile);
            }
            Err(source) => self.fail(event_loop, Error::Frame { source }),
        }
    }

    fn handle_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                info!("window closed");
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                debug!("window resized to {}×{} px", size.width, size.height);
                self.update_state(|state| state.set_size(size.width, size.height));
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                info!("window scale factor changed to {scale_factor}");
                self.update_state(|state| state.set_scale_factor(scale_factor));
            }
            WindowEvent::Occluded(is_occluded) => {
                debug!("window occluded: {is_occluded}");
                self.update_state(|state| state.set_occluded(is_occluded));
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.is_alt_held = modifiers.state().alt_key();
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key,
                        state,
                        repeat,
                        ..
                    },
                ..
            } if is_fullscreen_toggle(physical_key, state, repeat, self.is_alt_held) => {
                self.toggle_mode();
            }
            _ => {}
        }
    }

    fn toggle_mode(&mut self) {
        let Some(open) = &self.window else {
            return;
        };
        let mode = open.state.mode().toggled();
        open.window.set_fullscreen(mode.fullscreen());
        info!("window mode: {mode:?}");
        self.update_state(|state| state.set_mode(mode));
    }

    /// Applies `change` to the window's state, and gives the new state to the presentation. Window changes are
    /// rare (a resize, a toggle): replacing the resource then costs nothing per frame.
    fn update_state(&mut self, change: impl FnOnce(&mut WindowState)) {
        let Some(open) = &mut self.window else {
            return;
        };
        change(&mut open.state);
        self.app.world_mut().insert_resource(open.state);
    }
}

impl ApplicationHandler for Runner<'_> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        match open_window(event_loop, &self.settings) {
            Ok(open) => {
                let state = open.state;
                info!(
                    "window opened: {}×{} px, scale factor {}, {:?}",
                    state.width(),
                    state.height(),
                    state.scale_factor(),
                    state.mode()
                );
                self.app.world_mut().insert_resource(state);
                self.window = Some(open);
            }
            Err(source) => self.fail(event_loop, Error::Window { source }),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        // The frame is not event handling: its own zones (`app.frame`) measure it.
        if matches!(event, WindowEvent::RedrawRequested) {
            self.run_frame(event_loop);
            return;
        }
        profile_scope!("platform.event");
        profile_count!("platform.events", 1);
        self.handle_event(event_loop, event);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(open) = &self.window else {
            return;
        };
        if open.state.is_visible() {
            event_loop.set_control_flow(ControlFlow::Poll);
            open.window.request_redraw();
        } else {
            // A hidden window gets no redraw on some systems: the frame runs from here.
            self.run_frame(event_loop);
            event_loop.set_control_flow(ControlFlow::wait_duration(HIDDEN_FRAME_INTERVAL));
        }
    }
}

/// Creates the window `settings` describe, and its state as the OS reports it.
fn open_window(
    event_loop: &ActiveEventLoop,
    settings: &WindowSettings,
) -> Result<OpenWindow, OsError> {
    let attributes = Window::default_attributes()
        .with_title(settings.title.as_str())
        .with_inner_size(LogicalSize::new(settings.width, settings.height))
        .with_fullscreen(settings.mode.fullscreen());
    let window = event_loop.create_window(attributes)?;
    let size = window.inner_size();
    let state = WindowState::new(
        size.width,
        size.height,
        window.scale_factor(),
        settings.mode,
    );
    Ok(OpenWindow { window, state })
}
