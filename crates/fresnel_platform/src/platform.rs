//! The platform: SDL started, its event pump and the gamepads plugged in.

use sdl3::event::Event as SdlEvent;
use sdl3::gamepad::Gamepad;
use sdl3::joystick::JoystickId;

use crate::{Error, Event, GamepadId, GamepadKind, Window, WindowConfig};

/// The window system and the devices of the machine, through SDL3.
///
/// A game creates one platform, on its main thread, and keeps it until it quits: SDL stops when it
/// is dropped. It opens the windows and collects the events of the frame. Every gamepad plugged in
/// is opened as soon as SDL sees it, so that its events are read.
pub struct Platform {
    video: sdl3::VideoSubsystem,
    gamepad: sdl3::GamepadSubsystem,
    events: sdl3::EventPump,
    /// The gamepads plugged in. A gamepad stops sending events once it is closed, so they stay
    /// open until they are unplugged.
    gamepads: Vec<(JoystickId, Gamepad)>,
    /// Kept last, so that SDL stops after everything above is dropped.
    _sdl: sdl3::Sdl,
}

impl Platform {
    /// Starts SDL, its window system and its gamepads.
    ///
    /// # Errors
    ///
    /// Returns an error if SDL fails to start, if no window system is available, or if a
    /// platform already exists. It also fails when called on another thread than the first one
    /// that started SDL: the platform must be created on the main thread.
    pub fn new() -> Result<Self, Error> {
        let sdl = sdl3::init()?;
        let video = sdl.video()?;
        let gamepad = sdl.gamepad()?;
        let events = sdl.event_pump()?;
        fresnel_log::info!(
            "SDL {} started, video driver {}",
            sdl3::version::version(),
            video.current_video_driver()
        );
        Ok(Self {
            video,
            gamepad,
            events,
            gamepads: Vec::new(),
            _sdl: sdl,
        })
    }

    /// Opens a window with the given settings.
    ///
    /// # Errors
    ///
    /// Returns an error if SDL fails to open the window, for example if a size does not fit in an
    /// `i32`.
    pub fn create_window(&self, config: &WindowConfig) -> Result<Window, Error> {
        Window::new(&self.video, config)
    }

    /// Replaces the content of `events` with the events received since the previous call.
    ///
    /// Called once per frame. `events` is cleared first, and keeps its capacity: reusing the same
    /// vector every frame avoids allocating.
    pub fn poll_events(&mut self, events: &mut Vec<Event>) {
        events.clear();
        while let Some(event) = self.events.poll_event() {
            let event = match event {
                SdlEvent::GamepadAdded { which, .. } => self.open_gamepad(which),
                SdlEvent::GamepadRemoved { which, .. } => {
                    // A gamepad that could not be opened was never announced: its removal is not
                    // either.
                    self.close_gamepad(which)
                        .then(|| Event::from_sdl(&event))
                        .flatten()
                }
                _ => Event::from_sdl(&event),
            };
            events.extend(event);
        }
    }

    /// Opens a gamepad that was plugged in, and returns the event that announces it.
    fn open_gamepad(&mut self, id: JoystickId) -> Option<Event> {
        match self.gamepad.open(id) {
            Ok(gamepad) => {
                let kind = GamepadKind::from_sdl(gamepad.r#type());
                fresnel_log::info!(
                    "gamepad plugged in: {} ({kind:?})",
                    gamepad.name().unwrap_or_default()
                );
                self.gamepads.push((id, gamepad));
                Some(Event::GamepadAdded {
                    gamepad: GamepadId::from_sdl(id),
                    kind,
                })
            }
            Err(error) => {
                fresnel_log::warn!("a gamepad was plugged in but cannot be opened: {error}");
                None
            }
        }
    }

    /// Closes a gamepad that was unplugged, and returns whether it was open.
    fn close_gamepad(&mut self, id: JoystickId) -> bool {
        let count = self.gamepads.len();
        self.gamepads.retain(|(open, _)| *open != id);
        let was_open = self.gamepads.len() < count;
        if was_open {
            fresnel_log::info!("gamepad unplugged");
        }
        was_open
    }
}
