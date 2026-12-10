//! How many point lights the frame and each tile of the screen take (ADR 0044): a setting of the quality presets.

use serde::{Deserialize, Serialize};

/// How the renderer bounds what point lights cost: the most lighting the frame, and the most each tile of the
/// screen lists. A setting of [`RenderQuality`](crate::RenderQuality).
///
/// The screen is cut into tiles of 32×32 pixels; each pixel pays only for the lights whose range reaches what its
/// tile shows. Beyond either limit, the **brightest** lights are kept (the most lumens; the entity of the smallest
/// index between equals), with a warning every 5 s: a frame has too many lights, or a tile too many at once.
///
/// ```
/// use fresnel_ecs::World;
/// use fresnel_render::{LightCulling, QualityPreset, RenderQuality};
///
/// let mut world = World::new();
/// // High, with fewer lights: a cheaper worst case per pixel.
/// world.insert_resource(RenderQuality {
///     light_culling: LightCulling {
///         max_point_lights: 1_024,
///         max_lights_per_tile: 64,
///         ..LightCulling::default()
///     },
///     ..QualityPreset::High.quality()
/// });
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LightCulling {
    /// Point lights in view lighting the frame, at most. Lights out of view never count. Each costs 32 bytes of
    /// GPU memory, and the culling of every tile tests each.
    pub max_point_lights: u32,
    /// Lights a tile lists, at most, from 1: what a pixel pays for in the worst case. Each costs 4 bytes of GPU
    /// memory per tile: 2 MB at 1080p and 8 MB at 4K for 256.
    pub max_lights_per_tile: u32,
    /// Whether each pixel reads its tile's lights (`true`), or every light of the frame, as before culling: the
    /// same picture, slower, to compare.
    pub is_enabled: bool,
}

impl LightCulling {
    /// Default [`max_point_lights`](Self::max_point_lights): culling and lighting take under 0.5 ms at 1080p on the
    /// reference GPU, even crowded (`docs/performance.md#tiled-light-culling-78-december-2026`).
    pub const DEFAULT_MAX_POINT_LIGHTS: u32 = 4_096;
    /// Default [`max_lights_per_tile`](Self::max_lights_per_tile): only tiles over silhouettes reach it, crowded
    /// with 4,096 lights; 2 MB of lists at 1080p.
    pub const DEFAULT_MAX_LIGHTS_PER_TILE: u32 = 256;
}

impl Default for LightCulling {
    /// [`DEFAULT_MAX_POINT_LIGHTS`](Self::DEFAULT_MAX_POINT_LIGHTS) point lights,
    /// [`DEFAULT_MAX_LIGHTS_PER_TILE`](Self::DEFAULT_MAX_LIGHTS_PER_TILE) per tile, culling enabled.
    fn default() -> Self {
        Self {
            max_point_lights: Self::DEFAULT_MAX_POINT_LIGHTS,
            max_lights_per_tile: Self::DEFAULT_MAX_LIGHTS_PER_TILE,
            is_enabled: true,
        }
    }
}
