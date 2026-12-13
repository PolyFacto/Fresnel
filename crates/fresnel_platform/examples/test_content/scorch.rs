//! The test scene's scorch mark (`scorch`, docs/asset-pipeline.md#the-test-scene): a decal's image (ADR 0081),
//! which the demos laying decals share.

use std::error::Error;

use fresnel_assets::{Assets, Handle, PackedSprite, VirtualFileSystem, VirtualPath};
use fresnel_render::Decal;

/// The scorch mark's description, in the content.
const SCORCH: &str = "sprites/scorch/sprite.ron";
/// How bright its embers glow where white, in candelas per square meter: a dim red glow, far below the braziers'
/// fires.
pub const EMBERS_NITS: f32 = 60.0;
/// The golden angle, in degrees: each mark laid is turned by it from the previous one, so that no two line up.
const TURN_DEG: f32 = 137.508;

/// Starts loading the scorch mark from `content` into `assets`.
pub fn load(
    assets: &mut Assets<PackedSprite>,
    content: &VirtualFileSystem,
) -> Result<Handle<PackedSprite>, Box<dyn Error>> {
    Ok(assets.load(content, &VirtualPath::new(SCORCH)?))
}

/// The `index`th scorch mark of `sprite` laid: flat on the ground, turned from the previous one, its embers
/// glowing; it stays until removed.
pub fn mark(sprite: Handle<PackedSprite>, index: u32) -> Decal {
    Decal {
        aim_heading: (index as f32 * TURN_DEG).to_radians(),
        emission_nits: EMBERS_NITS,
        ..Decal::new(sprite)
    }
}
