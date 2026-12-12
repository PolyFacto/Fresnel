//! The windowed runner: answers the window's events and runs one frame of the app per displayed frame.

use std::sync::Arc;
use std::time::{Duration, Instant};

use fresnel_app::App;
#[cfg(feature = "profiling")]
use fresnel_app::FrameTime;
use fresnel_core::math::Vec2;
#[cfg(feature = "profiling")]
use fresnel_core::profile::collect_frame;
use fresnel_core::{debug, info, profile_count, profile_scope};
use fresnel_input::{Actions, ButtonInput, InputDevice};
use fresnel_jobs::JobSystem;
use fresnel_render::Renderer;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::PhysicalKey;
use winit::window::{Window, WindowId};

use crate::clock::FrameClock;
use crate::error::Error;
#[cfg(feature = "profiling")]
use crate::frame_profile::LastFrameProfile;
#[cfg(feature = "dev")]
use crate::gamepads::Gamepads;
use crate::host::{GameArea, Host, HostFlow};
use crate::pacing::{FrameLimiter, FramePacing};
use crate::settings::WindowSettings;
#[cfg(feature = "dev")]
use crate::shortcut::is_debug_view_switch;
use crate::shortcut::is_fullscreen_toggle;
#[cfg(feature = "profiling")]
use crate::shortcut::is_profiling_overlay_toggle;
use crate::state::WindowState;

/// Time between two frames while the window is hidden, in which case nothing is drawn and nothing waits for
/// the display: a 60 Hz pace, enough for the simulation to keep up with real time without spending a core.
const HIDDEN_FRAME_INTERVAL: Duration = Duration::from_nanos(16_666_667);

/// The window, what the presentation knows of it, and what draws into it.
struct OpenWindow {
    /// Shared with the renderer, whose surface must not outlive the window.
    window: Arc<Window>,
    state: WindowState,
    renderer: Renderer,
}

/// Drives an [`App`] from the window's event loop, hosted by `H`: the game alone, or an editor.
///
/// While the window is visible, each pass of the loop asks for a redraw, and the redraw runs a frame, then
/// the host renders it: VSync and the frame limiter ([`FramePacing`]) pace the loop. While it is hidden, frames
/// run every [`HIDDEN_FRAME_INTERVAL`] instead, so that the simulation keeps pace with real time, and draw nothing.
pub(crate) struct Runner<'a, H: Host> {
    app: &'a mut App,
    jobs: &'a JobSystem,
    host: &'a mut H,
    settings: WindowSettings,
    window: Option<OpenWindow>,
    clock: FrameClock,
    /// The pacing applied to the renderer and the limiter, which the [`FramePacing`] resource may change.
    pacing: FramePacing,
    limiter: FrameLimiter,
    is_alt_held: bool,
    /// The gamepads, in development builds, if the system lets them be read.
    #[cfg(feature = "dev")]
    gamepads: Option<Gamepads>,
    error: Option<Error>,
}

impl<'a, H: Host> Runner<'a, H> {
    /// The runner of `app`, hosted by `host`. With the `dev` feature, opens the gamepads.
    pub(crate) fn new(
        app: &'a mut App,
        jobs: &'a JobSystem,
        host: &'a mut H,
        settings: WindowSettings,
    ) -> Self {
        Self {
            app,
            jobs,
            host,
            window: None,
            clock: FrameClock::new(),
            pacing: settings.pacing,
            limiter: FrameLimiter::new(settings.pacing.max_frame_rate),
            settings,
            is_alt_held: false,
            #[cfg(feature = "dev")]
            gamepads: Gamepads::new(),
            error: None,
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

    /// A frame of the visible window: waits for the frame limiter, runs the app's frame, applies a change of
    /// [`FramePacing`], then renders.
    fn run_visible_frame(&mut self, event_loop: &ActiveEventLoop) {
        if self.error.is_some() {
            return;
        }
        self.limiter.wait();
        if self.run_app_frame(event_loop) {
            self.apply_pacing();
            self.render(event_loop);
        }
        self.collect_profile();
    }

    /// A frame of the hidden window: the app's frame alone, with nothing to draw.
    fn run_hidden_frame(&mut self, event_loop: &ActiveEventLoop) {
        if self.error.is_some() {
            return;
        }
        self.run_app_frame(event_loop);
        self.collect_profile();
    }

    /// Runs the app's frame with the game's time since the previous one, as the host has it pass, after preparing
    /// the app and reporting the gamepads' events; returns whether it succeeded.
    fn run_app_frame(&mut self, event_loop: &ActiveEventLoop) -> bool {
        self.prepare_app();
        #[cfg(feature = "dev")]
        if let Some(gamepads) = &mut self.gamepads {
            gamepads.poll(self.app.world_mut().resource_mut::<Actions>());
        }
        let elapsed = self.host.game_time(self.clock.lap(Instant::now()));
        match self.app.frame(elapsed, self.jobs) {
            Ok(_) => true,
            Err(source) => {
                self.fail(event_loop, Error::Frame { source });
                false
            }
        }
    }

    /// Gives the app what it runs with, unless it has it already: the renderer's presentation systems (after the
    /// game's), the [`FramePacing`] in use, the window's state as the game sees it (the host's game area) and,
    /// with the `profiling` feature, the [`LastFrameProfile`] resource. Cheap once given: the host may have put
    /// another app in place (an editor's Play), which gets them before its first frame.
    fn prepare_app(&mut self) {
        fresnel_render::add_render_systems(self.app);
        let world = self.app.world_mut();
        if world.resource::<FramePacing>().is_none() {
            world.insert_resource(self.pacing);
        }
        #[cfg(feature = "profiling")]
        if world.resource::<LastFrameProfile>().is_none() {
            world.insert_resource(LastFrameProfile::default());
        }
        if let Some(open) = &self.window {
            let state = game_window(open.state, self.host.game_area());
            if world.resource::<WindowState>() != Some(&state) {
                world.insert_resource(state);
            }
        }
    }

    /// Applies the [`FramePacing`] resource to the renderer and the limiter, if the presentation changed it.
    fn apply_pacing(&mut self) {
        let Some(&pacing) = self.app.world().resource::<FramePacing>() else {
            return;
        };
        if pacing == self.pacing {
            return;
        }
        info!("frame pacing: {pacing}");
        self.pacing = pacing;
        self.limiter.set_max_frame_rate(pacing.max_frame_rate);
        if let Some(open) = &mut self.window {
            open.renderer.set_vsync(pacing.is_vsync_enabled);
        }
    }

    /// Has the host draw the frame; closes the window if it asks to.
    fn render(&mut self, event_loop: &ActiveEventLoop) {
        let Some(open) = &mut self.window else {
            return;
        };
        match self.host.render(&open.window, self.app, &mut open.renderer) {
            Ok(HostFlow::Continue) => {}
            Ok(HostFlow::Exit) => {
                info!("window closed by its host");
                event_loop.exit();
            }
            Err(source) => self.fail(event_loop, Error::Render { source }),
        }
    }

    /// Collects the frame's profile into [`LastFrameProfile`], which also keeps the profiler's buffers bounded,
    /// and gives it to the profiling overlay.
    fn collect_profile(&mut self) {
        #[cfg(feature = "profiling")]
        {
            let world = self.app.world_mut();
            let frame_secs = world
                .resource::<FrameTime>()
                .map_or(0.0, FrameTime::frame_secs);
            let Some(last) = world.resource_mut::<LastFrameProfile>() else {
                return;
            };
            collect_frame(last.profile_mut());
            if let Some(open) = &mut self.window {
                open.renderer.record_frame_profile(
                    last.profile(),
                    Duration::try_from_secs_f32(frame_secs).unwrap_or_default(),
                );
            }
        }
    }

    /// Answers `event`, which the host used if `is_used`: then only the window follows it.
    fn handle_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent, is_used: bool) {
        match event {
            WindowEvent::CloseRequested => {
                if self.host.close_requested() {
                    info!("window closed");
                    event_loop.exit();
                }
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
            WindowEvent::Focused(is_focused) => self.set_focused(is_focused),
            // The host used it: neither the game nor the shortcuts hear it.
            _ if is_used => {}
            WindowEvent::CursorMoved { position, .. } => {
                // Sub-pixel precision is all a cursor needs: `f32` keeps it on any screen.
                self.report_cursor(Some(Vec2::new(position.x as f32, position.y as f32)));
            }
            WindowEvent::CursorLeft { .. } => self.report_cursor(None),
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
            #[cfg(feature = "profiling")]
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key,
                        state,
                        repeat,
                        ..
                    },
                ..
            } if is_profiling_overlay_toggle(physical_key, state, repeat) => {
                if let Some(open) = &mut self.window {
                    open.renderer.toggle_profiling_overlay();
                }
            }
            #[cfg(feature = "dev")]
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key,
                        state,
                        repeat,
                        ..
                    },
                ..
            } if is_debug_view_switch(physical_key, state, repeat) => {
                if let Some(open) = &mut self.window {
                    open.renderer.show_next_debug_view();
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(key),
                        state,
                        ..
                    },
                ..
            } => self.report_button(ButtonInput::Key(key), state),
            WindowEvent::MouseInput { state, button, .. } => {
                self.report_button(ButtonInput::Mouse(button), state);
            }
            _ => {}
        }
    }

    /// Reports a button that went up or down to the game's actions, if it has some: the keyboard and the mouse
    /// become the last device used.
    fn report_button(&mut self, input: ButtonInput, state: ElementState) {
        let Some(actions) = self.app.world_mut().resource_mut::<Actions>() else {
            return;
        };
        match state {
            ElementState::Pressed => {
                actions.press(input);
                actions.set_last_device(InputDevice::KeyboardMouse);
            }
            ElementState::Released => actions.release(input),
        }
    }

    /// Reports where the cursor is in the window to the game's actions, if it has some, from the top-left corner
    /// of the host's game area; or that it left the window (`None`). A cursor that moves makes the keyboard and the
    /// mouse the last device used.
    fn report_cursor(&mut self, cursor: Option<Vec2>) {
        let origin = self
            .host
            .game_area()
            .map_or(Vec2::ZERO, |area| area.min.as_vec2());
        let cursor = cursor.map(|cursor| cursor - origin);
        let Some(actions) = self.app.world_mut().resource_mut::<Actions>() else {
            return;
        };
        actions.set_cursor(cursor);
        if cursor.is_some() {
            actions.set_last_device(InputDevice::KeyboardMouse);
        }
    }

    /// The window gained or lost the focus: without it, the gamepads are ignored, and every button held is
    /// released, since the window will not hear them go up.
    fn set_focused(&mut self, is_focused: bool) {
        #[cfg(feature = "dev")]
        if let Some(gamepads) = &mut self.gamepads {
            gamepads.set_focused(is_focused);
        }
        if is_focused {
            return;
        }
        debug!("window lost the focus: every button released");
        if let Some(actions) = self.app.world_mut().resource_mut::<Actions>() {
            actions.release_all();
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

    /// Applies `change` to the window's state, and keeps the renderer the window's size. The app sees the new
    /// state from its next frame ([`prepare_app`](Self::prepare_app)).
    fn update_state(&mut self, change: impl FnOnce(&mut WindowState)) {
        let Some(open) = &mut self.window else {
            return;
        };
        change(&mut open.state);
        open.renderer
            .resize(open.state.width(), open.state.height());
    }
}

impl<H: Host> ApplicationHandler for Runner<'_, H> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        match open_window(event_loop, &self.settings) {
            Ok(open) => {
                let state = open.state;
                info!(
                    "window opened: {}×{} px, scale factor {}, {:?}, {}",
                    state.width(),
                    state.height(),
                    state.scale_factor(),
                    state.mode(),
                    self.pacing
                );
                self.host.open(&open.window, &open.renderer);
                self.window = Some(open);
            }
            Err(error) => self.fail(event_loop, error),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        // The frame is not event handling: its own zones (`app.frame`) measure it.
        if matches!(event, WindowEvent::RedrawRequested) {
            self.run_visible_frame(event_loop);
            return;
        }
        profile_scope!("platform.event");
        profile_count!("platform.events", 1);
        let is_used = self
            .window
            .as_ref()
            .is_some_and(|open| self.host.window_event(&open.window, &event));
        self.handle_event(event_loop, event, is_used);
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
            self.run_hidden_frame(event_loop);
            event_loop.set_control_flow(ControlFlow::wait_duration(HIDDEN_FRAME_INTERVAL));
        }
    }
}

/// The state of `window` as the game sees it: the size of the host's game `area`, if it shows in one.
fn game_window(window: WindowState, area: Option<GameArea>) -> WindowState {
    let mut state = window;
    if let Some(area) = area {
        state.set_size(area.size.x, area.size.y);
    }
    state
}

/// Creates the window `settings` describe, its state as the OS reports it, and its renderer.
///
/// # Errors
///
/// [`Error::Window`] if the OS refuses the window, [`Error::Render`] if no GPU can draw into it.
fn open_window(
    event_loop: &ActiveEventLoop,
    settings: &WindowSettings,
) -> Result<OpenWindow, Error> {
    let attributes = Window::default_attributes()
        .with_title(settings.title.as_str())
        .with_inner_size(LogicalSize::new(settings.width, settings.height))
        .with_fullscreen(settings.mode.fullscreen());
    let window = Arc::new(
        event_loop
            .create_window(attributes)
            .map_err(|source| Error::Window { source })?,
    );
    let size = window.inner_size();
    let state = WindowState::new(
        size.width,
        size.height,
        window.scale_factor(),
        settings.mode,
    );
    let renderer = Renderer::new(
        Arc::clone(&window),
        size.width,
        size.height,
        settings.pacing.is_vsync_enabled,
    )
    .map_err(|source| Error::Render { source })?;
    Ok(OpenWindow {
        window,
        state,
        renderer,
    })
}
