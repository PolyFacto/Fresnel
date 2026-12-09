//! How bright light spreads around itself, as through a real lens: the bloom (ADR 0046).

use fresnel_ecs::Resource;

/// The bloom, a resource the presentation and the quality presets may change (ADR 0046): bright parts of the
/// image (fires, emission, polished metal catching a light) glow softly around them, as through a real lens.
///
/// It has no threshold: every pixel spreads a share of its light, [`intensity`](Self::intensity), over blurred
/// copies of the image, each twice as wide as the one before, and keeps the rest. Light is moved, never added:
/// only what is much brighter than white leaves a visible glow. It applies to the exposed light, before the
/// [`Tonemapping`](crate::Tonemapping).
///
/// The glow keeps its size on the screen at every resolution: 4K is sharper than 1080p, not tighter. Without the
/// resource, [`Bloom::default`].
///
/// ```
/// use fresnel_ecs::World;
/// use fresnel_render::{Bloom, BloomResolution};
///
/// let mut world = World::new();
/// // A lower quality preset: the bloom from a quarter of the screen's resolution, half to a third of the cost.
/// world.insert_resource(Bloom {
///     resolution: BloomResolution::Quarter,
///     ..Bloom::default()
/// });
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bloom {
    /// The share of each pixel's light spread around it, from 0 (none) to 1 (all of it, a blur). A few
    /// hundredths: more reads as fog over the whole image.
    pub intensity: f32,
    /// How far the glow reaches: the coarsest copy is `2^levels` times smaller than the screen, each level
    /// doubling the reach. Coarse levels cost almost nothing; at least the first of the
    /// [`resolution`](Self::resolution), at most what the screen's size allows.
    pub levels: u32,
    /// The resolution of the finest copy: what the bloom costs.
    pub resolution: BloomResolution,
    /// Whether the image blooms. Off, the bloom costs nothing.
    pub is_enabled: bool,
}

impl Resource for Bloom {}

/// The resolution of the bloom's finest copy, which sets what it costs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BloomResolution {
    /// Half of the screen's width and height: the glow's tightest edge included.
    #[default]
    Half,
    /// A quarter of the screen's width and height: half to a third of the cost, without the tightest edge of the
    /// glow (a highlight of a few pixels blooms less).
    Quarter,
}

impl BloomResolution {
    /// The level of the finest copy: the screen's size is halved this many times.
    pub(crate) fn first_level(self) -> u32 {
        match self {
            Self::Half => 1,
            Self::Quarter => 2,
        }
    }
}

impl Bloom {
    /// Default [`intensity`](Self::intensity): fires and emission glow clearly, the image stays sharp. Chosen by
    /// the founder in the test scene demo against 0.02, 0.04 and 0.16, which starts to veil the whole image.
    pub const DEFAULT_INTENSITY: f32 = 0.08;
    /// Default [`levels`](Self::levels): the coarsest copy is 64 times smaller than the screen.
    pub const DEFAULT_LEVELS: u32 = 6;
}

impl Default for Bloom {
    /// [`DEFAULT_INTENSITY`](Self::DEFAULT_INTENSITY), [`DEFAULT_LEVELS`](Self::DEFAULT_LEVELS), from half the
    /// screen's resolution, enabled.
    fn default() -> Self {
        Self {
            intensity: Self::DEFAULT_INTENSITY,
            levels: Self::DEFAULT_LEVELS,
            resolution: BloomResolution::default(),
            is_enabled: true,
        }
    }
}
