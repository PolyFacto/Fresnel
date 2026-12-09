//! Packed sprites ready to draw: each frame of each animation and direction as the [`Sprite`] it shows, cut from
//! the albedo of its atlas page.

use std::f32::consts::TAU;
use std::time::Duration;

use fresnel_assets::{
    Assets, Handle, PackedFrame, PackedSprite, ProjectSettings, SpriteLayer, VirtualFileSystem,
};
use fresnel_core::log::Level;
use fresnel_core::math::Vec2;
use fresnel_core::{log_every, warn};
use fresnel_ecs::{Res, ResMut, Resource};

use crate::animated_sprite::AnimatedSprite;
use crate::asset_mirror::{AssetMirror, Mirrored};
use crate::color::Color;
use crate::sprite::{Sprite, TextureRegion};
use crate::texture::Texture;

/// Least time between two reports of sprites playing an animation they do not have: they may be thousands, every
/// frame.
const MISSING_ANIMATION_REPORT_INTERVAL: Duration = Duration::from_secs(5);

/// A packed sprite ready to draw.
#[derive(Debug)]
pub(crate) struct SpriteSheet {
    /// What messages call it: its description's path.
    name: String,
    animations: Vec<SheetAnimation>,
}

/// An animation of a [`SpriteSheet`].
#[derive(Debug)]
pub(crate) struct SheetAnimation {
    name: String,
    frames_per_second: f32,
    directions: u32,
    frames_per_direction: u32,
    /// Direction by direction, then frame by frame: `None` for a frame where nothing shows, or whose page could
    /// not be named.
    frames: Vec<Option<Sprite>>,
}

impl SpriteSheet {
    /// The sheet of `packed`, called `name`, whose page `p` is `pages[p]`, at `pixels_per_meter`. Frames on
    /// pages `pages` lacks are not drawn.
    fn new(
        name: String,
        packed: &PackedSprite,
        pages: &[Handle<Texture>],
        pixels_per_meter: f32,
    ) -> Self {
        let frame_sprite = |frame: &PackedFrame| {
            let page = *pages.get(frame.page as usize)?;
            let page_size = packed.page_sizes_px.get(frame.page as usize)?;
            frame_sprite(frame, page, *page_size, pixels_per_meter)
        };
        let animations = packed
            .animations
            .iter()
            .map(|animation| SheetAnimation {
                name: animation.name.clone(),
                frames_per_second: animation.frames_per_second,
                directions: packed.directions,
                frames_per_direction: animation.frames.first().map_or(0, Vec::len) as u32,
                frames: animation
                    .frames
                    .iter()
                    .flatten()
                    .map(frame_sprite)
                    .collect(),
            })
            .collect();
        Self { name, animations }
    }

    /// The animation called `name`.
    fn animation(&self, name: &str) -> Option<&SheetAnimation> {
        self.animations
            .iter()
            .find(|animation| animation.name == name)
    }
}

impl SheetAnimation {
    /// How long a loop of it lasts, in seconds.
    pub(crate) fn duration_secs(&self) -> f32 {
        self.frames_per_direction as f32 / self.frames_per_second
    }

    /// The sprite of the frame shown `time_secs` after the start, seen from the direction nearest `heading`;
    /// `None` where nothing shows.
    fn sprite(&self, time_secs: f32, heading: f32) -> Option<&Sprite> {
        let frame = wrapped(
            (time_secs * self.frames_per_second).floor(),
            self.frames_per_direction,
        );
        let direction = wrapped(
            (heading / TAU * self.directions as f32).round(),
            self.directions,
        );
        let index = direction as usize * self.frames_per_direction as usize + frame as usize;
        self.frames.get(index)?.as_ref()
    }
}

/// `step`, a whole number, wrapped into `0..count`, the way a loop goes round: -1 is `count - 1`.
fn wrapped(step: f32, count: u32) -> u32 {
    // A step too large for an `i64` (or not a number) only happens to a game holding nonsense: any frame will do.
    (step as i64).rem_euclid(i64::from(count.max(1))) as u32
}

/// The sprite showing `frame`, cut from `page`, of `page_size_px`, at `pixels_per_meter`; `None` if nothing
/// shows in it.
fn frame_sprite(
    frame: &PackedFrame,
    page: Handle<Texture>,
    page_size_px: (u32, u32),
    pixels_per_meter: f32,
) -> Option<Sprite> {
    let pixels = |(x, y): (u32, u32)| Vec2::new(x as f32, y as f32);
    let size_px = pixels(frame.size_px);
    if size_px.x == 0.0 || size_px.y == 0.0 {
        return None;
    }
    let page_px = pixels(page_size_px);
    let position_px = pixels(frame.position_px);
    let anchor_px = Vec2::new(frame.anchor_px.0 as f32, frame.anchor_px.1 as f32);
    Some(Sprite {
        texture: page,
        region: TextureRegion {
            min: position_px / page_px,
            max: (position_px + size_px) / page_px,
        },
        size: size_px / pixels_per_meter,
        // From the top left corner in the frame, from the bottom left one in sprites.
        anchor: Vec2::new(anchor_px.x / size_px.x, 1.0 - anchor_px.y / size_px.y),
        tint: Color::WHITE,
    })
}

/// Every packed sprite of the [`Assets<PackedSprite>`] resource ready to draw, a resource the presentation keeps
/// in step with it (system `render.sprite_sheets`).
#[derive(Debug, Default)]
pub(crate) struct SpriteSheets {
    sheets: AssetMirror<PackedSprite, SpriteSheet>,
}

impl Resource for SpriteSheets {}

impl SpriteSheets {
    /// Makes the sheets of the packed sprites that became ready, or were reloaded, since the previous call: loads
    /// the albedo of their pages, next to their description in `files`, into `textures`.
    fn update(
        &mut self,
        packed: &Assets<PackedSprite>,
        textures: &mut Assets<Texture>,
        files: &VirtualFileSystem,
        pixels_per_meter: f32,
    ) {
        self.sheets.update(packed, |handle, sprite| {
            let Some(path) = packed.path(handle) else {
                warn!(
                    "packed sprite {} was made in code: its pages cannot be found, it is not drawn",
                    handle.index()
                );
                return SpriteSheet::new(
                    format!("packed sprite {}", handle.index()),
                    sprite,
                    &[],
                    pixels_per_meter,
                );
            };
            let directory = path.parent();
            let pages: Vec<Handle<Texture>> = (0..sprite.page_sizes_px.len() as u32)
                .map(|page| {
                    let file = directory
                        .join(&SpriteLayer::Albedo.page_file(page))
                        .expect("page file names follow the path rules");
                    textures.load(files, &file)
                })
                .collect();
            SpriteSheet::new(format!("`{path}`"), sprite, &pages, pixels_per_meter)
        });
    }

    /// The animation `sprite` plays: the one it names, or the first one of its packed sprite if it has none of
    /// that name, which is reported. `None` until the packed sprite is ready, or if it failed.
    pub(crate) fn animation(&self, sprite: &AnimatedSprite) -> Option<&SheetAnimation> {
        let Some(Mirrored::Ready(sheet)) = self.sheets.get(sprite.sprite) else {
            return None;
        };
        sheet.animation(sprite.animation).or_else(|| {
            let first = sheet.animations.first()?;
            log_every!(
                MISSING_ANIMATION_REPORT_INTERVAL,
                Level::Warn,
                "{} has no animation `{}`: playing `{}`",
                sheet.name,
                sprite.animation,
                first.name
            );
            Some(first)
        })
    }

    /// What `sprite` shows now: its frame, from its direction, tinted; `None` where nothing shows.
    pub(crate) fn sprite_of(&self, sprite: &AnimatedSprite) -> Option<Sprite> {
        let frame = self
            .animation(sprite)?
            .sprite(sprite.time_secs, sprite.heading)?;
        Some(Sprite {
            tint: sprite.tint,
            ..*frame
        })
    }
}

/// The presentation system `render.sprite_sheets`: makes the sheets of the packed sprites that became ready or
/// were reloaded, and starts loading their pages.
pub(crate) fn build_sprite_sheets(
    mut sheets: ResMut<SpriteSheets>,
    packed: Res<Assets<PackedSprite>>,
    mut textures: ResMut<Assets<Texture>>,
    files: Res<VirtualFileSystem>,
    settings: Res<ProjectSettings>,
) {
    sheets.update(&packed, &mut textures, &files, settings.pixels_per_meter);
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

    use fresnel_assets::PackedAnimation;

    use super::*;

    /// Pixels per meter of the tests: 10 pixels are half a meter.
    const PIXELS_PER_METER: f32 = 20.0;
    const PAGE: Handle<Texture> = Handle::from_index(3);

    /// The frame of direction `direction` and frame `frame`: on page 0, its position telling them apart.
    fn frame(direction: u32, frame: u32) -> PackedFrame {
        PackedFrame {
            page: 0,
            position_px: (frame * 10, direction * 20),
            size_px: (10, 20),
            anchor_px: (5, 15),
        }
    }

    /// A sprite seen from 4 directions, `walk` of 4 frames at 8 per second, on one page of 40 × 80 pixels.
    fn packed() -> PackedSprite {
        PackedSprite {
            page_sizes_px: vec![(40, 80)],
            depth_range_m: (-1.0, 1.0),
            directions: 4,
            animations: vec![PackedAnimation {
                name: "walk".to_owned(),
                frames_per_second: 8.0,
                frames: (0..4)
                    .map(|direction| (0..4).map(|index| frame(direction, index)).collect())
                    .collect(),
            }],
        }
    }

    fn walk(sheet: &SpriteSheet) -> &SheetAnimation {
        sheet.animation("walk").expect("the test sprite walks")
    }

    /// The (direction, frame) of the sprite `walk` shows at `time_secs` facing `heading`.
    fn shown(sheet: &SpriteSheet, time_secs: f32, heading: f32) -> (u32, u32) {
        let sprite = walk(sheet)
            .sprite(time_secs, heading)
            .expect("every frame shows");
        let corner = sprite.region.min * Vec2::new(40.0, 80.0);
        (
            (corner.y / 20.0).round() as u32,
            (corner.x / 10.0).round() as u32,
        )
    }

    fn sheet() -> SpriteSheet {
        SpriteSheet::new("test".to_owned(), &packed(), &[PAGE], PIXELS_PER_METER)
    }

    #[test]
    fn the_frame_follows_the_time_and_loops() {
        let sheet = sheet();
        assert_eq!(walk(&sheet).duration_secs(), 0.5);
        for (time_secs, expected) in [
            (0.0, 0),
            (0.124, 0),
            (0.125, 1),
            (0.49, 3),
            (0.5, 0),
            (1.3, 2),
        ] {
            assert_eq!(shown(&sheet, time_secs, 0.0).1, expected, "{time_secs}");
        }
        assert_eq!(shown(&sheet, -0.1, 0.0).1, 3, "before the start");
    }

    #[test]
    fn the_direction_is_the_nearest_to_the_heading() {
        let sheet = sheet();
        // Direction d of 4 faces d × 90°: 0 faces +Y, 1 faces +X.
        for (heading, expected) in [
            (0.0, 0),
            (FRAC_PI_4 - 0.01, 0),
            (FRAC_PI_4 + 0.01, 1),
            (FRAC_PI_2, 1),
            (PI, 2),
            (-FRAC_PI_2, 3),
            (-0.1, 0),
            (2.0 * TAU + FRAC_PI_2, 1),
        ] {
            assert_eq!(shown(&sheet, 0.0, heading).0, expected, "{heading}");
        }
    }

    #[test]
    fn a_frame_is_cut_from_its_page_and_stands_on_its_anchor() {
        let sheet = sheet();
        let sprite = walk(&sheet).sprite(0.125, FRAC_PI_2).expect("shows");
        assert_eq!(sprite.texture, PAGE);
        // Frame 1 of direction 1: 10 × 20 pixels at (10, 20) of a 40 × 80 page.
        assert_eq!(sprite.region.min, Vec2::new(0.25, 0.25));
        assert_eq!(sprite.region.max, Vec2::new(0.5, 0.5));
        assert_eq!(sprite.size, Vec2::new(0.5, 1.0));
        // 5 pixels from the left, 15 from the top: 5 from the bottom.
        assert_eq!(sprite.anchor, Vec2::new(0.5, 0.25));
        assert_eq!(sprite.tint, Color::WHITE);
    }

    #[test]
    fn empty_frames_and_frames_without_a_page_show_nothing() {
        let mut packed = packed();
        packed.animations[0].frames[0][1].size_px = (0, 0);
        let sheet = SpriteSheet::new("test".to_owned(), &packed, &[PAGE], PIXELS_PER_METER);
        assert!(walk(&sheet).sprite(0.125, 0.0).is_none(), "empty");
        assert!(walk(&sheet).sprite(0.0, 0.0).is_some());
        let without_pages = SpriteSheet::new("test".to_owned(), &packed, &[], PIXELS_PER_METER);
        assert!(walk(&without_pages).sprite(0.0, 0.0).is_none(), "no page");
    }
}
