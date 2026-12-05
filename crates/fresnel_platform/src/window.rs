//! The window of the game.

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};

use crate::Error;

/// The video drivers of SDL that give a native window, on which `wgpu` can draw.
///
/// `sdl3` reads the handles without checking that they exist: with another driver, such as the
/// offscreen driver of the tests, it builds a null handle on Windows and panics on Linux. The
/// handles are only asked from these drivers.
const NATIVE_VIDEO_DRIVERS: [&str; 3] = ["windows", "x11", "wayland"];

/// Identifies a window, in the [`Event`](crate::Event)s about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(u32);

impl WindowId {
    /// The identifier of a window of SDL.
    pub(crate) fn from_sdl(id: u32) -> Self {
        Self(id)
    }
}

/// Settings of a window, given to [`Platform::create_window`](crate::Platform::create_window).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowConfig {
    /// Title shown in the title bar and the task bar.
    pub title: String,
    /// Width of the window, in window coordinates (see [`Window::size`]).
    pub width: u32,
    /// Height of the window, in window coordinates (see [`Window::size`]).
    pub height: u32,
    /// Whether the player can resize the window by dragging its borders.
    pub resizable: bool,
    /// Whether the window covers the whole screen, without borders.
    pub fullscreen: bool,
}

impl WindowConfig {
    /// A resizable window, not fullscreen, with the given title and size.
    #[must_use]
    pub fn new(title: impl Into<String>, width: u32, height: u32) -> Self {
        Self {
            title: title.into(),
            width,
            height,
            resizable: true,
            fullscreen: false,
        }
    }
}

/// A window of the game: it is closed when dropped.
///
/// A window lives on the main thread, like the [`Platform`](crate::Platform) that opened it.
/// It implements [`HasWindowHandle`] and [`HasDisplayHandle`], which `wgpu` takes to create a
/// surface on it. Since a window cannot be sent to another thread, the surface is created with
/// `wgpu::Instance::create_surface_unsafe`, and dropped before the window.
pub struct Window {
    window: sdl3::video::Window,
}

impl Window {
    /// Opens a window with the given settings.
    pub(crate) fn new(video: &sdl3::VideoSubsystem, config: &WindowConfig) -> Result<Self, Error> {
        let mut builder = video.window(&config.title, config.width, config.height);
        // The surface is drawn in pixels: on a screen with a scale of 150 % or 200 %, the surface
        // must have the real size of the screen in pixels, not the size in window coordinates.
        builder.high_pixel_density();
        if config.resizable {
            builder.resizable();
        }
        if config.fullscreen {
            builder.fullscreen();
        }
        let window = builder.build()?;
        fresnel_log::info!(
            "window \"{}\" opened: {}x{}, {}x{} pixels",
            config.title,
            config.width,
            config.height,
            window.size_in_pixels().0,
            window.size_in_pixels().1
        );
        Ok(Self { window })
    }

    /// The identifier of the window, given in the events about it.
    #[must_use]
    pub fn id(&self) -> WindowId {
        WindowId::from_sdl(self.window.id())
    }

    /// The size of the window, `(width, height)`, in window coordinates.
    ///
    /// Window coordinates are those of the mouse positions. On a screen scaled by the operating
    /// system, they differ from pixels: see [`Window::size_in_pixels`].
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        self.window.size()
    }

    /// The size of the drawable area of the window, `(width, height)`, in pixels: the size of the
    /// surface drawn into it.
    #[must_use]
    pub fn size_in_pixels(&self) -> (u32, u32) {
        self.window.size_in_pixels()
    }

    /// How many pixels one window coordinate covers: `1.0` on a screen that is not scaled, `2.0`
    /// on a screen scaled to 200 %.
    #[must_use]
    pub fn pixel_density(&self) -> f32 {
        self.window.pixel_density()
    }

    /// Resizes the window, in window coordinates.
    ///
    /// The system may refuse or adjust the size, for example in fullscreen: the new size is known
    /// for sure from the [`Event::Resized`](crate::Event::Resized) that follows.
    ///
    /// # Errors
    ///
    /// Returns an error if SDL fails to resize the window, or if a size does not fit in an `i32`.
    pub fn set_size(&mut self, width: u32, height: u32) -> Result<(), Error> {
        self.window.set_size(width, height)?;
        Ok(())
    }

    /// Switches the window to fullscreen, or back to a window.
    ///
    /// # Errors
    ///
    /// Returns an error if SDL fails to change the mode of the window.
    pub fn set_fullscreen(&mut self, fullscreen: bool) -> Result<(), Error> {
        self.window.set_fullscreen(fullscreen)?;
        Ok(())
    }

    /// Changes the title shown in the title bar and the task bar.
    ///
    /// # Errors
    ///
    /// Returns an error if the title holds a null character.
    pub fn set_title(&mut self, title: &str) -> Result<(), Error> {
        self.window
            .set_title(title)
            .map_err(|error| Error::new(error.to_string()))
    }

    /// Whether the window is a native window of the system, which has handles.
    fn is_native(&self) -> bool {
        NATIVE_VIDEO_DRIVERS.contains(&self.window.subsystem().current_video_driver())
    }
}

/// Fails with [`HandleError::NotSupported`] when the window is not a native window of the system,
/// for example with the offscreen video driver.
impl HasWindowHandle for Window {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        if !self.is_native() {
            return Err(HandleError::NotSupported);
        }
        self.window.window_handle()
    }
}

/// Fails with [`HandleError::NotSupported`] when the window is not a native window of the system,
/// for example with the offscreen video driver.
impl HasDisplayHandle for Window {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        if !self.is_native() {
            return Err(HandleError::NotSupported);
        }
        self.window.display_handle()
    }
}
