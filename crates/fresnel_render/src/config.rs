//! Settings of the renderer, set by each game.

use fresnel_math::IsoProjection;

/// Default reference resolution, `(width, height)` in pixels: the screen size the art is made
/// for.
pub const DEFAULT_REFERENCE_SIZE: (u32, u32) = (1920, 1080);

/// Settings of a [`Renderer`](crate::Renderer), given to
/// [`Renderer::new`](crate::Renderer::new).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderConfig {
    /// The isometric projection of the art of the game: the size of a tile and of one unit of
    /// height, in reference pixels.
    pub projection: IsoProjection,
    /// The reference resolution, `(width, height)` in pixels: the screen size the art is made
    /// for, on which one pixel of a sprite of scale `1.0` covers one pixel.
    ///
    /// It is scaled by the largest factor that fits it in the screen, and the remaining pixels
    /// show more of the world instead of black bars.
    pub reference_size: (u32, u32),
    /// The colour of the pixels no sprite covers, red, green and blue in sRGB, as in an image.
    pub clear_color: [u8; 3],
    /// Whether each frame waits for the refresh of the screen, which avoids tearing.
    pub vsync: bool,
}

impl RenderConfig {
    /// Settings for the art of `projection`, with the reference resolution
    /// [`DEFAULT_REFERENCE_SIZE`], a black background and vsync on.
    #[must_use]
    pub fn new(projection: IsoProjection) -> Self {
        Self {
            projection,
            reference_size: DEFAULT_REFERENCE_SIZE,
            clear_color: [0, 0, 0],
            vsync: true,
        }
    }
}
