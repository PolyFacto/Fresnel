//! Enriched sprites: the layers each frame is made of, and the description of a sprite packed into atlases by
//! `fresnel_tools pack` (docs/asset-pipeline.md, ADR 0038).

mod decode;

use serde::{Deserialize, Serialize};

pub use decode::{FrameLocation, SpriteProblem};

/// The layers of every frame of an enriched sprite (ADR 0004): the G-buffer the engine lights.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpriteLayer {
    /// Base color in sRGB, and coverage in alpha: 0 or 1, nothing between.
    Albedo,
    /// World-space normal (Z up), each component mapped from [-1, 1] to [0, 1].
    Normal,
    /// Depth along the camera's view, across the sprite's depth range: 0 nearest the camera.
    Depth,
    /// Depth of the model's back behind each pixel, mapped as [`Depth`](Self::Depth): the first surface behind
    /// the one seen that faces away from the camera, where the model ends along the view. What casts shadows in
    /// screen space fills the depths from one to the other.
    BackDepth,
    /// Ambient occlusion, roughness and metallic, in that order (glTF's).
    Orm,
    /// Emitted color, in sRGB.
    Emission,
}

impl SpriteLayer {
    /// Every layer, in the order of the documentation.
    pub const ALL: [Self; 6] = [
        Self::Albedo,
        Self::Normal,
        Self::Depth,
        Self::BackDepth,
        Self::Orm,
        Self::Emission,
    ];

    /// The layer's name, which names its files: `albedo`, `normal`, `depth`, `back_depth`, `orm` or `emission`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Albedo => "albedo",
            Self::Normal => "normal",
            Self::Depth => "depth",
            Self::BackDepth => "back_depth",
            Self::Orm => "orm",
            Self::Emission => "emission",
        }
    }

    /// The name of the [`GpuImage`](crate::GpuImage) file holding this layer of atlas page `page`, next to the
    /// packed sprite's description: `<layer>_<page>.ftex`, such as `normal_0.ftex`.
    #[must_use]
    pub fn page_file(self, page: u32) -> String {
        format!("{}_{page}.ftex", self.name())
    }
}

/// A sprite packed into atlases: where each frame of each animation and direction lies in the atlas pages, and
/// where its anchor is. Written by `fresnel_tools pack` as RON, next to the pages it describes.
///
/// Each page holds every [`SpriteLayer`], one block-compressed [`GpuImage`](crate::GpuImage) file per layer
/// ([`SpriteLayer::page_file`]), all laid out alike: a frame lies at the same place in every layer of its page.
///
/// It is an [`Asset`](crate::Asset): loading one reads and checks its description, and refuses it with a
/// [`SpriteProblem`] if it is not whole and consistent. Its pages are loaded by what draws it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackedSprite {
    /// Width and height of each atlas page, in pixels: multiples of 4, for block compression.
    pub page_sizes_px: Vec<(u32, u32)>,
    /// Depths the depth layer spans, in meters along the camera's view from the anchor's: the layer's 0 is the
    /// first, nearer the camera, its 1 the second.
    pub depth_range_m: (f32, f32),
    /// Directions the sprite was rendered from, evenly spread: direction `d` faces the compass heading
    /// `d × 360° / directions`, 0 facing +Y.
    pub directions: u32,
    /// The animations, at least one.
    pub animations: Vec<PackedAnimation>,
    /// Whether its model casts shadows through a [`ShadowMesh`](crate::ShadowMesh), in the file
    /// [`SHADOW_MESH_FILE`](Self::SHADOW_MESH_FILE) next to the description (ADR 0061): its pixels showing what
    /// that mesh holds then cast none in screen space. Left out of the description when `false`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub shadow_mesh: bool,
    /// The Blender model it was rendered from, relative to the game's root (the directory of its project
    /// settings), its names separated by `/`: where its [`PackSettings`](crate::PackSettings) lie, for the
    /// editor. Left out when unknown (rendered before the tools recorded it, or from a model outside any path
    /// relative to the root); the engine never reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Whether decals land on it (ADR 0081), as its pack settings said when packed: `None` in descriptions packed
    /// before the setting, which [`takes_decals`](Self::takes_decals) reads from its animations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decals: Option<bool>,
    /// Whether it is a decal's texture (ADR 0081): one frame seen from straight above, its albedo's alpha graded,
    /// drawn by decals and never as a sprite. Left out of the description when `false`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub decal: bool,
    /// Whether, as a decal, it flattens what it lies on (ADR 0084), as its pack settings said when packed: its
    /// relief replaces the surface's, as still water's. Left out of the description when `false`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub flattens: bool,
}

impl PackedSprite {
    /// The animation of a sprite rendered from a model without animation (a pillar, a crate): one frame, seen from
    /// every direction. Named so by the Blender render script (docs/asset-pipeline.md).
    pub const STATIC_ANIMATION: &'static str = "static";
    /// Name of its description's file, at the root of its directory, which is named after the sprite
    /// (`sprites/lantern/sprite.ron`): rendered, or packed.
    pub const DESCRIPTION_FILE: &'static str = "sprite.ron";
    /// Name of the file of its [`ShadowMesh`](crate::ShadowMesh), next to its description, rendered or packed.
    pub const SHADOW_MESH_FILE: &'static str = "shadow.fshm";

    /// Whether its model has no animation: one frame, [`STATIC_ANIMATION`](Self::STATIC_ANIMATION).
    #[must_use]
    pub fn is_static(&self) -> bool {
        matches!(self.animations.as_slice(), [only] if only.name == Self::STATIC_ANIMATION)
    }

    /// Whether decals land on it (ADR 0081): as its pack settings said, else if its model is
    /// [static](Self::is_static), so that characters stay clean. A decal's texture takes none.
    #[must_use]
    pub fn takes_decals(&self) -> bool {
        !self.decal && self.decals.unwrap_or_else(|| self.is_static())
    }
}

/// Whether `value` is `false`: what is left out of a description.
fn is_false(value: &bool) -> bool {
    !value
}

/// One animation of a packed sprite.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackedAnimation {
    /// Its name, which games play it by: lowercase letters, digits, `_` and `-`.
    pub name: String,
    /// How fast it plays.
    pub frames_per_second: f32,
    /// Its frames, direction by direction: `frames[d][f]` is frame `f` seen from direction `d`. Every direction
    /// has the same number of frames.
    pub frames: Vec<Vec<PackedFrame>>,
}

/// Where one frame lies in the atlas pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackedFrame {
    /// The page it lies on, from 0.
    pub page: u32,
    /// Its top left corner in the page, in pixels from the page's top left corner.
    pub position_px: (u32, u32),
    /// Its width and height, in pixels: (0, 0) for a frame where nothing shows, which takes no room.
    pub size_px: (u32, u32),
    /// The anchor, where the sprite meets its entity's position in the world: in pixels from the frame's top
    /// left corner, at a corner between pixels. It may lie outside the frame (a model floating above its anchor).
    pub anchor_px: (i32, i32),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_files_are_named_after_their_layer_and_page() {
        assert_eq!(SpriteLayer::Albedo.page_file(0), "albedo_0.ftex");
        assert_eq!(SpriteLayer::Emission.page_file(12), "emission_12.ftex");
    }

    #[test]
    fn a_packed_sprite_reads_back_as_written() {
        let frame = PackedFrame {
            page: 1,
            position_px: (64, 8),
            size_px: (40, 96),
            anchor_px: (20, -3),
        };
        let sprite = PackedSprite {
            page_sizes_px: vec![(512, 256), (128, 128)],
            depth_range_m: (-1.5, 1.5),
            directions: 2,
            animations: vec![PackedAnimation {
                name: "walk".to_owned(),
                frames_per_second: 12.0,
                frames: vec![vec![frame], vec![frame]],
            }],
            shadow_mesh: true,
            model: Some("art/hero.blend".to_owned()),
            decals: Some(true),
            decal: false,
            flattens: false,
        };
        let text = ron::to_string(&sprite).expect("a packed sprite can be written");
        let read: PackedSprite = ron::from_str(&text).expect("a packed sprite can be read");
        assert_eq!(read, sprite);
    }

    /// A sprite of one animation called `animation`, taking decals as `decals` says, a decal's texture if
    /// `decal`.
    fn sprite(animation: &str, decals: Option<bool>, decal: bool) -> PackedSprite {
        PackedSprite {
            page_sizes_px: vec![(4, 4)],
            depth_range_m: (0.0, 1.0),
            directions: 1,
            animations: vec![PackedAnimation {
                name: animation.to_owned(),
                frames_per_second: 1.0,
                frames: vec![Vec::new()],
            }],
            shadow_mesh: false,
            model: None,
            decals,
            decal,
            flattens: false,
        }
    }

    #[test]
    fn static_sprites_take_decals_and_animated_ones_do_not_unless_their_settings_say() {
        assert!(sprite(PackedSprite::STATIC_ANIMATION, None, false).takes_decals());
        assert!(!sprite("walk", None, false).takes_decals());
        assert!(sprite("walk", Some(true), false).takes_decals());
        assert!(!sprite(PackedSprite::STATIC_ANIMATION, Some(false), false).takes_decals());
    }

    #[test]
    fn a_decals_texture_takes_no_decal() {
        assert!(!sprite(PackedSprite::STATIC_ANIMATION, None, true).takes_decals());
    }
}
