//! How the frame smooths sprites' edges, which a pixel is too coarse to show.

use std::fmt;

use fresnel_ecs::Resource;

/// The anti-aliasing, a resource the presentation and the quality presets may change: what smooths the edges of
/// sprites, which show where their image covers more than half a pixel: hard, stair-stepped.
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
    /// From coverage: each sprite records in the G-buffer where its edge passes within the pixel, from its image's
    /// coverage; a pass blends each pixel it cuts with its neighbor across it by the share each covers. Edges move
    /// smoothly as sprites and the camera do, even where little contrasts; specks thinner than a pixel are not
    /// recovered.
    Coverage,
}

impl Resource for AntiAliasing {}

impl fmt::Display for AntiAliasing {
    /// As the profiling overlay and the logs show it.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Off => "off",
            Self::Fxaa => "FXAA",
            Self::Smaa => "SMAA",
            Self::Coverage => "from coverage",
        })
    }
}
