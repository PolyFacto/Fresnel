//! Settings of the renderer, set by each game.

use fresnel_math::IsoProjection;

/// Default reference resolution, `(width, height)` in pixels: the screen size the art is made
/// for.
pub const DEFAULT_REFERENCE_SIZE: (u32, u32) = (1920, 1080);

/// Default reach of the sprites, in reference pixels: the height of the default reference
/// resolution, so that a sprite as tall as the screen is still drawn when its position is out of
/// it.
pub const DEFAULT_SPRITE_REACH: f32 = 1080.0;

/// Default reach of the lights, in tiles: twice the reach of the default light, enough for a
/// large lamp.
pub const DEFAULT_LIGHT_REACH: f32 = 16.0;

/// Default reach of the post-processing volumes, in tiles: enough for a large cave or a whole
/// district of a town.
pub const DEFAULT_VOLUME_REACH: f32 = 64.0;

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
    /// How far the image of a sprite may reach from the point of the ground under its position,
    /// along the width or the height of the screen, in reference pixels: its size around its
    /// anchor, and its height above the ground.
    ///
    /// When the world holds a [`SpatialIndex`](fresnel_spatial::SpatialIndex), the renderer asks
    /// it for the entities whose position is at most this far from the screen. A sprite that
    /// reaches further may vanish near the edges of the screen: the renderer logs it, once per
    /// image. A smaller reach makes each frame look at fewer sprites.
    pub sprite_reach: f32,
    /// How far the light of a point light or of a spot may reach from the point of the ground
    /// under its position, along the ground, in tiles: its reach, plus the length of its offset
    /// along the ground (see [`Light`](crate::Light)).
    ///
    /// When the world holds a [`SpatialIndex`](fresnel_spatial::SpatialIndex), the renderer asks
    /// it for the lights whose position is at most this far from the ground under the screen. A
    /// light that reaches further may go dark near the edges of the screen: the renderer logs
    /// it, once. A smaller reach makes each frame look at fewer lights.
    pub light_reach: f32,
    /// How far a local [`PostProcessVolume`](crate::PostProcessVolume) may apply from the point
    /// of the ground under its position, along the ground, in tiles: from the centre of its
    /// shape to its farthest point, plus its blend distance.
    ///
    /// When the world holds a [`SpatialIndex`](fresnel_spatial::SpatialIndex), the renderer asks
    /// it for the volumes whose position is at most this far from the point of the ground at the
    /// centre of the camera. A volume that reaches further may not apply where it should: the
    /// renderer logs it, once. A smaller reach makes each frame look at fewer volumes.
    pub volume_reach: f32,
}

impl RenderConfig {
    /// Settings for the art of `projection`, with the reference resolution
    /// [`DEFAULT_REFERENCE_SIZE`], a black background, vsync on, the reach of the sprites
    /// [`DEFAULT_SPRITE_REACH`], the reach of the lights [`DEFAULT_LIGHT_REACH`] and the reach of
    /// the volumes [`DEFAULT_VOLUME_REACH`].
    #[must_use]
    pub fn new(projection: IsoProjection) -> Self {
        Self {
            projection,
            reference_size: DEFAULT_REFERENCE_SIZE,
            clear_color: [0, 0, 0],
            vsync: true,
            sprite_reach: DEFAULT_SPRITE_REACH,
            light_reach: DEFAULT_LIGHT_REACH,
            volume_reach: DEFAULT_VOLUME_REACH,
        }
    }
}
