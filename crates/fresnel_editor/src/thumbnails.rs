//! Thumbnails of the content's packed sprites, and of the prefabs showing one: the albedo of the frame a piece
//! not turned shows, cut from its atlas page, drawn by the renderer as the scene's sprites read it. The content
//! browser asks for them as it shows them; they load in the background, like the scene's assets.

use std::collections::HashMap;

use egui::{Rect, pos2};
use fresnel_assets::{
    Assets, Handle, LoadState, PackedSprite, SceneComponent, SceneRegistry, SceneValue,
    SpriteLayer, VirtualFileSystem, VirtualPath, load_asset,
};
use fresnel_core::math::Vec2;
use fresnel_ecs::World;
use fresnel_render::{AnimatedSprite, Texture};

use crate::history::Components;

/// What a sprite's description is called, in the directory of its pages.
pub(crate) const SPRITE_FILE: &str = "sprite.ron";
/// The field of an animated sprite's saved form naming its sprite.
const SPRITE_FIELD: &str = "sprite";

/// A sprite's thumbnail.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Thumbnail {
    /// The atlas page holding its albedo.
    pub(crate) texture: Handle<Texture>,
    /// Where the frame lies in the page, from 0 to 1.
    pub(crate) uv: Rect,
    /// The frame's size, in pixels: its shape.
    pub(crate) size_px: Vec2,
    /// The sprite's first animation, which a sprite placed alone plays.
    pub(crate) animation: String,
    /// Whether it is a decal's image: placed alone, it is laid as a decal.
    pub(crate) is_decal: bool,
}

/// Where a sprite's thumbnail stands.
#[derive(Debug)]
enum SpriteState {
    Loading(Handle<PackedSprite>),
    Ready(Thumbnail),
    /// It failed to load, or has no frame to show: the browser shows its name alone.
    Missing,
}

/// The thumbnails asked for so far, and those to load.
#[derive(Debug, Default)]
pub(crate) struct Thumbnails {
    /// By the path of the sprite's description.
    sprites: HashMap<VirtualPath, SpriteState>,
    /// The sprite each prefab shows, by the prefab's path: its first animated sprite's, if any.
    prefabs: HashMap<VirtualPath, Option<VirtualPath>>,
    /// Asked for in the frame, not known yet: sprites' and prefabs' paths.
    wanted: Vec<VirtualPath>,
}

impl Thumbnails {
    /// The thumbnail of the packed sprite described at `path`, once loaded; asked for if not known.
    pub(crate) fn sprite(&mut self, path: &VirtualPath) -> Option<&Thumbnail> {
        if !self.sprites.contains_key(path) {
            self.want(path);
        }
        match self.sprites.get(path)? {
            SpriteState::Ready(thumbnail) => Some(thumbnail),
            SpriteState::Loading(_) | SpriteState::Missing => None,
        }
    }

    /// The thumbnail of the prefab at `path`: its first animated sprite's, once loaded; asked for if not known.
    pub(crate) fn prefab(&mut self, path: &VirtualPath) -> Option<&Thumbnail> {
        match self.prefabs.get(path) {
            Some(Some(sprite)) => {
                let sprite = sprite.clone();
                self.sprite(&sprite)
            }
            Some(None) => None,
            None => {
                self.want(path);
                None
            }
        }
    }

    /// Forgets every thumbnail known: the content changed, its paths with it. Those shown again are asked for
    /// again; their sprites, loaded already, are found at once.
    pub(crate) fn forget(&mut self) {
        self.sprites.clear();
        self.prefabs.clear();
    }

    fn want(&mut self, path: &VirtualPath) {
        if !self.wanted.contains(path) {
            self.wanted.push(path.clone());
        }
    }

    /// Loads what was asked for into `world`, and makes the thumbnails of the sprites that loaded.
    pub(crate) fn update(&mut self, world: &mut World) {
        for path in std::mem::take(&mut self.wanted) {
            if path.as_str().ends_with(crate::document::PREFAB_EXTENSION) {
                let sprite = prefab_sprite(world, &path);
                self.prefabs.insert(path, sprite);
            } else if let Some(handle) = load_asset::<PackedSprite>(world, &path) {
                self.sprites.insert(path, SpriteState::Loading(handle));
            }
        }
        for (path, state) in &mut self.sprites {
            let SpriteState::Loading(handle) = *state else {
                continue;
            };
            let Some(sprites) = world.resource::<Assets<PackedSprite>>() else {
                continue;
            };
            match sprites.state(handle) {
                Some(LoadState::Loading) => {}
                Some(LoadState::Ready) => {
                    let sprite = sprites.get(handle);
                    let is_decal = sprite.is_some_and(|sprite| sprite.decal);
                    let made = sprite
                        .and_then(frame)
                        .and_then(|(page, uv, size_px, animation)| {
                            let albedo = path
                                .parent()
                                .join(&SpriteLayer::Albedo.page_file(page))
                                .ok()?;
                            let texture = load_asset::<Texture>(world, &albedo)?;
                            Some(Thumbnail {
                                texture,
                                uv,
                                size_px,
                                animation,
                                is_decal,
                            })
                        });
                    *state = made.map_or(SpriteState::Missing, SpriteState::Ready);
                }
                Some(LoadState::Failed) | None => *state = SpriteState::Missing,
            }
        }
    }
}

/// The frame of `sprite`'s first animation that a piece not turned shows (`Turn` 0 faces heading π: the middle
/// direction), first of its loop: its page, where it lies in it, its size in pixels, and the animation's name.
fn frame(sprite: &PackedSprite) -> Option<(u32, Rect, Vec2, String)> {
    let animation = sprite.animations.first()?;
    let direction = animation.frames.len() / 2;
    let frame = animation.frames.get(direction)?.first()?;
    let (page_width, page_height) = *sprite.page_sizes_px.get(frame.page as usize)?;
    let page = Vec2::new(page_width as f32, page_height as f32);
    let min = Vec2::new(frame.position_px.0 as f32, frame.position_px.1 as f32);
    let size = Vec2::new(frame.size_px.0 as f32, frame.size_px.1 as f32);
    if size.cmple(Vec2::ZERO).any() || page.cmple(Vec2::ZERO).any() {
        return None;
    }
    let (low, high) = (min / page, (min + size) / page);
    Some((
        frame.page,
        Rect::from_min_max(pos2(low.x, low.y), pos2(high.x, high.y)),
        size,
        animation.name.clone(),
    ))
}

/// The packed sprite the prefab at `path` of the content of `world` shows: its first animated sprite's. `None`
/// if it shows none, or cannot be read.
fn prefab_sprite(world: &World, path: &VirtualPath) -> Option<VirtualPath> {
    let files = world.resource::<VirtualFileSystem>()?;
    let registry = world.resource::<SceneRegistry>()?;
    let entities = registry.read_entities(&files.read(path).ok()?).ok()?;
    entities
        .iter()
        .find_map(|entity| sprite_of(&entity.components))
}

/// The packed sprite of the animated sprite among `components`, if any.
pub(crate) fn sprite_of(components: &Components) -> Option<VirtualPath> {
    let (_, value) = components
        .iter()
        .find(|(name, _)| *name == AnimatedSprite::NAME)?;
    match value.at(&[fresnel_assets::ValueStep::Field(SPRITE_FIELD)])? {
        SceneValue::String(path) => VirtualPath::new(path.as_str()).ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use fresnel_assets::{PackedAnimation, PackedFrame};

    use super::*;

    fn packed(directions: usize) -> PackedSprite {
        let frame = |x| PackedFrame {
            page: 0,
            position_px: (x, 10),
            size_px: (50, 20),
            anchor_px: (25, 20),
        };
        PackedSprite {
            page_sizes_px: vec![(200, 100)],
            depth_range_m: (0.0, 1.0),
            directions: directions as u32,
            animations: vec![PackedAnimation {
                name: "static".to_owned(),
                frames_per_second: 1.0,
                frames: (0..directions)
                    .map(|direction| vec![frame(direction as u32 * 50)])
                    .collect(),
            }],
            shadow_mesh: false,
            model: None,
            decals: None,
            decal: false,
            flattens: false,
        }
    }

    #[test]
    fn the_thumbnail_shows_the_frame_of_a_piece_not_turned() {
        let (page, uv, size, animation) = frame(&packed(4)).expect("a frame shows");
        assert_eq!(page, 0);
        assert_eq!(uv, Rect::from_min_max(pos2(0.5, 0.1), pos2(0.75, 0.3)));
        assert_eq!(size, Vec2::new(50.0, 20.0));
        assert_eq!(animation, "static");
        assert_eq!(frame(&packed(0)), None, "no direction");
    }
}
