//! How the frame smooths what a pixel is too coarse to show: sprites' edges and highlights thinner than a pixel.

use std::fmt;

use fresnel_ecs::Resource;

/// The anti-aliasing, a resource the presentation and the quality presets may change: what smooths sprites'
/// edges, and whether highlights thinner than a pixel are widened over it.
///
/// Without the resource, [`AntiAliasing::default`].
///
/// ```
/// use fresnel_ecs::World;
/// use fresnel_render::{AntiAliasing, EdgeAntiAliasing};
///
/// let mut world = World::new();
/// // A lower quality preset: the cheapest edge smoothing.
/// world.insert_resource(AntiAliasing {
///     edges: EdgeAntiAliasing::Fxaa,
///     ..AntiAliasing::default()
/// });
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AntiAliasing {
    /// What smooths the edges of sprites, after tonemapping.
    pub edges: EdgeAntiAliasing,
    /// Whether the lighting widens highlights thinner than a pixel over it, where a surface's normal varies within
    /// a pixel (polished metal seen small): dimmer but steady, instead of a speck that flickers as lights and
    /// sprites move.
    pub is_specular_enabled: bool,
}

impl Resource for AntiAliasing {}

impl fmt::Display for AntiAliasing {
    /// As the profiling overlay and the logs show it: "edges SMAA, specular on".
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let specular = if self.is_specular_enabled {
            "on"
        } else {
            "off"
        };
        write!(formatter, "edges {}, specular {specular}", self.edges)
    }
}

impl Default for AntiAliasing {
    /// [`EdgeAntiAliasing::Smaa`] and specular anti-aliasing.
    fn default() -> Self {
        Self {
            edges: EdgeAntiAliasing::default(),
            is_specular_enabled: true,
        }
    }
}

/// What smooths the edges of sprites, which show where their image covers more than half a pixel: hard, stair-
/// stepped. Each looks at the image the screen shows, after tonemapping.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EdgeAntiAliasing {
    /// Nothing: edges stay stair-stepped.
    Off,
    /// FXAA (Lottes, 2009): one pass blending each pixel along the edge it lies on. The cheapest; softens fine
    /// detail inside sprites a little too.
    Fxaa,
    /// SMAA 1x (Jimenez et al., 2012): finds the shape of each edge and blends only across it. Sharper than FXAA,
    /// in three passes.
    #[default]
    Smaa,
    /// From coverage: each sprite records in the G-buffer where its edge passes within the pixel, from its image's
    /// coverage; a pass blends each pixel it cuts with its neighbor across it by the share each covers. Edges move
    /// smoothly as sprites and the camera do, even where little contrasts; specks thinner than a pixel are not
    /// recovered.
    Coverage,
}

impl fmt::Display for EdgeAntiAliasing {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Off => "off",
            Self::Fxaa => "FXAA",
            Self::Smaa => "SMAA",
            Self::Coverage => "from coverage",
        })
    }
}
