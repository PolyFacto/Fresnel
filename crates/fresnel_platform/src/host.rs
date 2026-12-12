//! What the window runs the app in: the game alone, or a host such as an editor, which sees the window's events
//! before the game and draws the frames its own way (ADR 0065).

use fresnel_app::App;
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

    /// Draws the frame `app` just ran, through `renderer`; returns whether the window keeps running.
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
