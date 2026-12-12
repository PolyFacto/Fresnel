//! What the window runs the app in: the game alone, or a host such as an editor, which sees the window's events
//! before the game and draws the frames its own way (ADR 0065), and can play the game in a part of the window, at
//! its own pace (ADR 0068).

use std::time::Duration;

use fresnel_app::App;
use fresnel_core::math::UVec2;
use fresnel_render::Renderer;
use winit::event::WindowEvent;
use winit::window::Window;

/// Whether the window keeps running after a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostFlow {
    /// The next frame runs.
    Continue,
    /// The window closes after this frame, as if the player had closed it.
    Exit,
}

/// The part of the window a host shows the game in, in physical pixels: an editor's scene view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameArea {
    /// Its top-left corner, from the window's.
    pub min: UVec2,
    /// Its width and height.
    pub size: UVec2,
}

/// What hosts an app in the window, around the game: an editor's panels, through
/// [`run_hosted`](crate::run_hosted).
///
/// The windowed runner keeps doing everything else as for a game: the window's size, scale factor, fullscreen
/// toggle and visibility, the frame pacing, the app's frames, the gamepads.
pub trait Host {
    /// The window opened, with its `renderer`: before the first frame.
    fn open(&mut self, window: &Window, renderer: &Renderer);

    /// Sees `event` before the game; returns whether it used it. An event used does not reach the game's actions
    /// (keys, mouse buttons, the cursor), nor the window's shortcuts (Alt+Enter, F3, F4); the window still follows
    /// its own events (a resize, the focus, closing) either way.
    fn window_event(&mut self, window: &Window, event: &WindowEvent) -> bool;

    /// The player, or the system, asks to close the window; returns whether it closes. A host refusing (an editor
    /// asking first whether to save its changes) closes it later by returning [`HostFlow::Exit`] from
    /// [`render`](Self::render). The window closes by default.
    fn close_requested(&mut self) -> bool {
        true
    }

    /// Where the game shows in the window: the game sees that area as its window, its size in the
    /// [`WindowState`](crate::WindowState) resource and the cursor measured from its top-left corner. `None`, the
    /// default, is the whole window.
    fn game_area(&self) -> Option<GameArea> {
        None
    }

    /// How much time of the game a frame that lasted `real` runs: an editor pauses the game (none), steps it (a
    /// tick) or slows it down. The real time, by default.
    fn game_time(&mut self, real: Duration) -> Duration {
        real
    }

    /// Draws the frame `app` just ran, through `renderer`; returns whether the window keeps running.
    ///
    /// The host may put another app in place of `app`, such as an editor playing its game in an app of its own:
    /// the runner runs whichever app `app` holds, and gives it before each frame what [`run`](crate::run) gives
    /// the game's (the renderer's presentation systems, the [`WindowState`](crate::WindowState) and
    /// [`FramePacing`](crate::FramePacing) resources), and reports the window's input to it.
    ///
    /// # Errors
    ///
    /// Those of the renderer ([`Renderer::render`]): the window then closes.
    fn render(
        &mut self,
        window: &Window,
        app: &mut App,
        renderer: &mut Renderer,
    ) -> Result<HostFlow, fresnel_render::Error>;
}

/// The game alone: it hears every event, and is drawn across the window.
pub(crate) struct GameHost;

impl Host for GameHost {
    fn open(&mut self, _: &Window, _: &Renderer) {}

    fn window_event(&mut self, _: &Window, _: &WindowEvent) -> bool {
        false
    }

    fn render(
        &mut self,
        _: &Window,
        app: &mut App,
        renderer: &mut Renderer,
    ) -> Result<HostFlow, fresnel_render::Error> {
        renderer.render(app.world())?;
        Ok(HostFlow::Continue)
    }
}
