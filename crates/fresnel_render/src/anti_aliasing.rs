//! How the frame smooths sprites' edges, which a pixel is too coarse to show.

use std::fmt;

use fresnel_ecs::Resource;

/// The anti-aliasing, a resource the presentation and the quality presets may change: what smooths the edges of
/// sprites, which show where their image covers more than half a pixel: hard, stair-stepped; and, for the temporal
/// anti-aliasing, what steadies the detail thinner than a pixel.
///
/// Without the resource, [`AntiAliasing::default`].
///
/// ```
/// use fresnel_ecs::World;
/// use fresnel_render::AntiAliasing;
///
/// let mut world = World::new();
/// // A lower quality preset: the cheapest edge smoothing.
/// world.insert_resource(AntiAliasing::Fxaa);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AntiAliasing {
    /// Nothing: edges stay stair-stepped.
    Off,
    /// FXAA (Lottes, 2009): one pass after tonemapping blending each pixel along the edge it lies on. The
    /// cheapest; softens fine detail inside sprites a little too.
    Fxaa,
    /// SMAA 1x (Jimenez et al., 2012): finds the shape of each edge after tonemapping and blends only across it.
    /// Sharper than FXAA, in three passes.
    #[default]
    Smaa,
    /// Temporal anti-aliasing: the camera moves by a fraction of a pixel at each frame, and each pixel blends the
    /// frame's light with what it showed before, followed through the camera's and the sprites' motion. Smooths
    /// edges and steadies the detail inside sprites and thin highlights, which the others cannot; softer, and what
    /// changes fast may trail for a few frames.
    Taa,
}

impl AntiAliasing {
    /// Whether the edges are smoothed after tonemapping, on the image the screen shows: FXAA and SMAA.
    pub(crate) fn smooths_edges_after_tonemapping(self) -> bool {
        matches!(self, Self::Fxaa | Self::Smaa)
    }
}

impl Resource for AntiAliasing {}

impl fmt::Display for AntiAliasing {
    /// As the profiling overlay and the logs show it.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Off => "off",
            Self::Fxaa => "FXAA",
            Self::Smaa => "SMAA",
            Self::Taa => "TAA",
        })
    }
}
