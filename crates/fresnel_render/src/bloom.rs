//! How bright light spreads around itself, as through a real lens: the bloom (ADR 0046).

use fresnel_ecs::Resource;
use serde::{Deserialize, Serialize};

/// How far the bloom reaches, a resource of the game (ADR 0046): bright parts of the image (fires, emission,
/// polished metal catching a light) glow softly around them, as through a real lens.
///
/// It has no threshold: every pixel spreads a share of its light, its intensity, over blurred copies of the image,
/// each twice as wide as the one before, and keeps the rest. Light is moved, never added: only what is much
/// brighter than white leaves a visible glow. It applies to the exposed light, before the
/// [`Tonemapping`](crate::Tonemapping). The intensity is set by place, as the rest of the look, through volumes
/// ([`PostProcess::bloom_intensity`](crate::PostProcess::bloom_intensity), ADR 0080): a few hundredths, more reads
/// as fog over the whole image; the reach, the size of its textures, is the game's.
///
/// The glow keeps its size on the screen at every resolution: 4K is sharper than 1080p, not tighter. What it
/// costs, and whether the player turned it off, are the player's settings: [`RenderQuality`](crate::RenderQuality)'s
/// `bloom`. Without the resource, [`Bloom::default`].
///
/// ```
/// use fresnel_ecs::World;
/// use fresnel_render::Bloom;
///
/// let mut world = World::new();
/// // A misty dungeon: a glow reaching further.
/// world.insert_resource(Bloom { levels: 7 });
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bloom {
    /// How far the glow reaches: the coarsest copy is `2^levels` times smaller than the screen, each level
    /// doubling the reach. Coarse levels cost almost nothing; at least the first of the [`BloomResolution`], at
    /// most what the screen's size allows.
    pub levels: u32,
}

impl Resource for Bloom {}

/// The resolution of the bloom's finest copy, which sets what it costs: a setting of
/// [`RenderQuality`](crate::RenderQuality).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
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
    /// The default intensity, the frame's without volumes naming one
    /// ([`FramePostProcess`](crate::FramePostProcess)): fires and emission glow clearly, the image stays sharp.
    /// Chosen by the founder in the test scene demo against 0.02, 0.04 and 0.16, which starts to veil the whole
    /// image.
    pub const DEFAULT_INTENSITY: f32 = 0.08;
    /// Default [`levels`](Self::levels): the coarsest copy is 64 times smaller than the screen.
    pub const DEFAULT_LEVELS: u32 = 6;
}

impl Default for Bloom {
    /// [`DEFAULT_LEVELS`](Self::DEFAULT_LEVELS).
    fn default() -> Self {
        Self {
            levels: Self::DEFAULT_LEVELS,
        }
    }
}
