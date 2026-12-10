//! How sharp or steady the detail inside packed sprites looks: the bias of the mipmap level their pages are read
//! at (ADR 0048).

use fresnel_ecs::Resource;

/// The mipmap bias, a resource the presentation and the quality presets may change: how many levels sharper
/// (below 0) or steadier (above 0) than their size on screen asks for the GPU reads the pages of packed sprites.
///
/// Packed sprites are drawn a little smaller than rendered, about 1.3 texels per screen pixel at 1080p: read at
/// their full size, their detail a texel wide shimmers as the camera moves; their mipmaps, smaller copies, are
/// steady but softer. A bias of −1 or less reads the full size whenever the sprites are not shrunk to half.
/// The GPU takes biases from −16 to 15.99.
///
/// Without the resource, [`MipmapBias::default`].
///
/// ```
/// use fresnel_ecs::World;
/// use fresnel_render::MipmapBias;
///
/// let mut world = World::new();
/// // Sharper sprites, for a game whose camera never moves.
/// world.insert_resource(MipmapBias(-0.5));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MipmapBias(pub f32);

impl MipmapBias {
    /// The default: chosen by eye on the test scene, the camera drifting (issue #92).
    pub const DEFAULT: Self = Self(0.0);
}

impl Default for MipmapBias {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl Resource for MipmapBias {}
