//! Packed sprites ready to draw: each frame of each animation and direction as the sprite it shows, cut from
//! the layers of its atlas page; and the mesh casting the shadows of those whose model has one (ADR 0061).

use std::f32::consts::{PI, TAU};
use std::time::Duration;

use fresnel_app::Turn;
use fresnel_assets::{
    Assets, Handle, PackedFrame, PackedSprite, ProjectSettings, ShadowMesh, SpriteLayer,
    VirtualFileSystem, VirtualPath,
};
use fresnel_core::log::Level;
use fresnel_core::math::Vec2;
use fresnel_core::{log_every, warn};
use fresnel_ecs::{Res, ResMut, Resource};

use crate::animated_sprite::AnimatedSprite;
use crate::asset_mirror::{AssetMirror, Mirrored};
use crate::color::Color;
use crate::drawn_sprite::{DrawnSprite, SpriteMaterial};
use crate::sprite::TextureRegion;
use crate::texture::Texture;

/// Least time between two reports of a problem of the sprites drawn (an animation they do not have, a turn their
/// directions do not show): they may be thousands, every frame.
const REPORT_INTERVAL: Duration = Duration::from_secs(5);
/// Quarter turns in a whole turn: a sprite drawn turned ([`Turn`]) shows its turned model when its directions are
/// a multiple of it.
const QUARTERS: u32 = 4;

/// An atlas page of packed sprites: its index in [`SpriteSheets::pages`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SpritePage(u32);

impl SpritePage {
    pub(crate) const fn from_index(index: u32) -> Self {
        Self(index)
    }

    pub(crate) fn index(self) -> u32 {
        self.0
    }
}

/// The textures holding the layers of an atlas page, in the order of [`SpriteLayer::ALL`].
pub(crate) type PageLayers = [Handle<Texture>; SpriteLayer::ALL.len()];

/// An atlas page of a packed sprite: the textures of its layers, and whether decals land on what it draws
/// ([`PackedSprite::takes_decals`], ADR 0081).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SheetPage {
    pub(crate) layers: PageLayers,
    pub(crate) takes_decals: bool,
}

/// A packed sprite ready to draw.
#[derive(Debug)]
pub(crate) struct SpriteSheet {
    /// What messages call it: its description's path.
    name: String,
    animations: Vec<SheetAnimation>,
    /// The mesh casting its model's shadows, if it has one.
    shadow_mesh: Option<Handle<ShadowMesh>>,
    /// Whether it is a decal's image, drawn by a [`Decal`](crate::Decal), never by an [`AnimatedSprite`].
    is_decal: bool,
    /// Whether, as a decal, it flattens what it lies on.
    flattens: bool,
}

/// A decal's image: what a [`Decal`](crate::Decal) showing it lays on the world.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DecalSheet<'a> {
    /// The image's one frame, as a sprite of it would show.
    pub(crate) frame: &'a DrawnSprite,
    /// Whether its relief replaces the surface's (still water), instead of being laid over it.
    pub(crate) flattens: bool,
}

/// A mesh casting the shadows of a sprite drawn this frame: the sprite's model, as the direction it is seen from
/// shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ShadowCaster {
    pub(crate) mesh: Handle<ShadowMesh>,
    /// Radians the model is turned by about Z, counterclockwise seen from above, from how it stands in its file.
    pub(crate) rotation: f32,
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
    frames: Vec<Option<DrawnSprite>>,
}

impl SpriteSheet {
    /// The sheet of `packed`, called `name`, whose page `p` is `pages[p]`, at `pixels_per_meter`, casting its
    /// shadows through `shadow_mesh` if any. Frames on pages `pages` lacks are not drawn.
    fn new(
        name: String,
        packed: &PackedSprite,
        pages: &[SpritePage],
        pixels_per_meter: f32,
        shadow_mesh: Option<Handle<ShadowMesh>>,
    ) -> Self {
        let depth_range_m = Vec2::from(packed.depth_range_m);
        let frame_sprite = |frame: &PackedFrame| {
            let page = *pages.get(frame.page as usize)?;
            let page_size = packed.page_sizes_px.get(frame.page as usize)?;
            let sprite = frame_sprite(frame, page, *page_size, pixels_per_meter)?;
            Some(DrawnSprite {
                depth_range_m,
                ..sprite
            })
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
        Self {
            name,
            animations,
            shadow_mesh,
            is_decal: packed.decal,
            flattens: packed.flattens,
        }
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
    fn sprite(&self, time_secs: f32, heading: f32) -> Option<&DrawnSprite> {
        let frame = wrapped(
            (time_secs * self.frames_per_second).floor(),
            self.frames_per_direction,
        );
        let index =
            self.direction(heading) as usize * self.frames_per_direction as usize + frame as usize;
        self.frames.get(index)?.as_ref()
    }

    /// The direction nearest `heading`, which shows the sprite facing it.
    fn direction(&self, heading: f32) -> u32 {
        wrapped(
            (heading / TAU * self.directions as f32).round(),
            self.directions,
        )
    }

    /// Radians the model is turned by, counterclockwise about Z, in the direction nearest `heading`: the model
    /// faces -Y in its file (heading π), and turning it counterclockwise lowers its heading.
    fn model_rotation(&self, heading: f32) -> f32 {
        PI - self.direction(heading) as f32 * TAU / self.directions as f32
    }
}

/// `step`, a whole number, wrapped into `0..count`, the way a loop goes round: -1 is `count - 1`.
fn wrapped(step: f32, count: u32) -> u32 {
    // A step too large for an `i64` (or not a number) only happens to a game holding nonsense: any frame will do.
    (step as i64).rem_euclid(i64::from(count.max(1))) as u32
}

/// The sprite showing `frame`, cut from `page`, of `page_size_px`, at `pixels_per_meter`, flat; `None` if nothing
/// shows in it.
fn frame_sprite(
    frame: &PackedFrame,
    page: SpritePage,
    page_size_px: (u32, u32),
    pixels_per_meter: f32,
) -> Option<DrawnSprite> {
    let pixels = |(x, y): (u32, u32)| Vec2::new(x as f32, y as f32);
    let size_px = pixels(frame.size_px);
    if size_px.x == 0.0 || size_px.y == 0.0 {
        return None;
    }
    let page_px = pixels(page_size_px);
    let position_px = pixels(frame.position_px);
    let anchor_px = Vec2::new(frame.anchor_px.0 as f32, frame.anchor_px.1 as f32);
    Some(DrawnSprite {
        material: SpriteMaterial::Packed(page),
        region: TextureRegion {
            min: position_px / page_px,
            max: (position_px + size_px) / page_px,
        },
        size: size_px / pixels_per_meter,
        // From the top left corner in the frame, from the bottom left one in sprites.
        anchor: Vec2::new(anchor_px.x / size_px.x, 1.0 - anchor_px.y / size_px.y),
        tint: Color::WHITE,
        depth_range_m: Vec2::ZERO,
        // The animated sprite's, when it is drawn.
        emission_nits: 0.0,
    })
}

/// Every packed sprite of the [`Assets<PackedSprite>`] resource ready to draw, a resource the presentation keeps
/// in step with it (system `render.sprite_sheets`).
#[derive(Debug, Default)]
pub(crate) struct SpriteSheets {
    sheets: AssetMirror<PackedSprite, SpriteSheet>,
    /// Every page of every sheet, once each, by [`SpritePage`] index: the renderer binds their layers.
    pages: Vec<SheetPage>,
}

impl Resource for SpriteSheets {}

impl SpriteSheets {
    /// Every page of the sheets, by [`SpritePage`] index: the textures of its layers, whether decals land on it.
    pub(crate) fn pages(&self) -> &[SheetPage] {
        &self.pages
    }

    /// Makes the sheets of the packed sprites that became ready, or were reloaded, since the previous call: loads
    /// every layer of their pages, next to their description in `files`, into `textures`, and their shadow mesh
    /// into `meshes`.
    fn update(
        &mut self,
        packed: &Assets<PackedSprite>,
        (textures, meshes): (&mut Assets<Texture>, &mut Assets<ShadowMesh>),
        files: &VirtualFileSystem,
        pixels_per_meter: f32,
    ) {
        let known_pages = &mut self.pages;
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
                    None,
                );
            };
            let directory = path.parent();
            let beside = |name: &str| -> VirtualPath {
                directory
                    .join(name)
                    .expect("the files of a packed sprite follow the path rules")
            };
            let pages: Vec<SpritePage> = (0..sprite.page_sizes_px.len() as u32)
                .map(|page| {
                    let layers = SpriteLayer::ALL
                        .map(|layer| textures.load(files, &beside(&layer.page_file(page))));
                    page_of(
                        known_pages,
                        SheetPage {
                            layers,
                            takes_decals: sprite.takes_decals(),
                        },
                    )
                })
                .collect();
            let shadow_mesh = sprite
                .shadow_mesh
                .then(|| meshes.load(files, &beside(PackedSprite::SHADOW_MESH_FILE)));
            SpriteSheet::new(
                format!("`{path}`"),
                sprite,
                &pages,
                pixels_per_meter,
                shadow_mesh,
            )
        });
    }

    /// The animation `sprite` plays: the one it names, or the first one of its packed sprite if it has none of
    /// that name, which is reported. `None` until the packed sprite is ready, or if it failed.
    pub(crate) fn animation(&self, sprite: &AnimatedSprite) -> Option<&SheetAnimation> {
        let Some(Mirrored::Ready(sheet)) = self.sheets.get(sprite.sprite) else {
            return None;
        };
        if sheet.is_decal {
            log_every!(
                REPORT_INTERVAL,
                Level::Warn,
                "{} is a decal's image: an animated sprite does not draw it, a `Decal` does",
                sheet.name
            );
            return None;
        }
        sheet.animation(sprite.animation).or_else(|| {
            let first = sheet.animations.first()?;
            log_every!(
                REPORT_INTERVAL,
                Level::Warn,
                "{} has no animation `{}`: playing `{}`",
                sheet.name,
                sprite.animation,
                first.name
            );
            Some(first)
        })
    }

    /// What `sprite` shows now, on an entity turned by `turn` if any: its frame, from its direction, tinted;
    /// `None` where nothing shows. A turned sprite is seen from the direction its turned model faces
    /// ([`Turn::heading`]), whatever its own heading.
    pub(crate) fn sprite_of(
        &self,
        sprite: &AnimatedSprite,
        turn: Option<&Turn>,
    ) -> Option<DrawnSprite> {
        let animation = self.animation(sprite)?;
        let frame = animation.sprite(sprite.time_secs, Self::heading(animation, sprite, turn))?;
        Some(DrawnSprite {
            tint: sprite.tint,
            emission_nits: sprite.emission_nits,
            ..*frame
        })
    }

    /// What the decal showing `sprite` lays on the world; `None` until the packed sprite is ready, if it failed, or if
    /// it is not a decal's image, which is reported.
    pub(crate) fn decal_of(&self, sprite: Handle<PackedSprite>) -> Option<DecalSheet<'_>> {
        let Some(Mirrored::Ready(sheet)) = self.sheets.get(sprite) else {
            return None;
        };
        if !sheet.is_decal {
            log_every!(
                REPORT_INTERVAL,
                Level::Warn,
                "{} is not a decal's image (pack setting `decal: true`): a `Decal` does not draw it",
                sheet.name
            );
            return None;
        }
        let animation = sheet.animations.first()?;
        Some(DecalSheet {
            frame: animation.frames.first()?.as_ref()?,
            flattens: sheet.flattens,
        })
    }

    /// The mesh casting the shadows of `sprite`, on an entity turned by `turn` if any, turned as the direction it
    /// is seen from shows its model; `None` if its model has none, or until its packed sprite is ready.
    pub(crate) fn shadow_caster_of(
        &self,
        sprite: &AnimatedSprite,
        turn: Option<&Turn>,
    ) -> Option<ShadowCaster> {
        let Some(Mirrored::Ready(sheet)) = self.sheets.get(sprite.sprite) else {
            return None;
        };
        let mesh = sheet.shadow_mesh?;
        let animation = self.animation(sprite)?;
        Some(ShadowCaster {
            mesh,
            rotation: animation.model_rotation(Self::heading(animation, sprite, turn)),
        })
    }

    /// The heading `sprite` of `animation` is seen from: its own, or the one its entity's `turn` gives.
    fn heading(animation: &SheetAnimation, sprite: &AnimatedSprite, turn: Option<&Turn>) -> f32 {
        turn.map_or(sprite.heading, |turn| {
            if !animation.directions.is_multiple_of(QUARTERS) {
                log_every!(
                    REPORT_INTERVAL,
                    Level::Warn,
                    "a turned sprite is rendered from {} directions: it is drawn from the nearest to its turn; \
                     render it from a multiple of {QUARTERS}",
                    animation.directions
                );
            }
            turn.heading()
        })
    }
}

/// The page of `pages` whose layers are `layers`, added if it is not there. Textures are loaded once per file:
/// a sheet made again after its description reloads finds its pages under the same handles, hence the same pages.
fn page_of(pages: &mut Vec<SheetPage>, page: SheetPage) -> SpritePage {
    let index = pages
        .iter()
        .position(|known| *known == page)
        .unwrap_or_else(|| {
            pages.push(page);
            pages.len() - 1
        });
    SpritePage::from_index(
        u32::try_from(index).expect("fewer pages than textures, counted in `u32`"),
    )
}

/// The presentation system `render.sprite_sheets`: makes the sheets of the packed sprites that became ready or
/// were reloaded, and starts loading their pages.
pub(crate) fn build_sprite_sheets(
    mut sheets: ResMut<SpriteSheets>,
    packed: Res<Assets<PackedSprite>>,
    mut textures: ResMut<Assets<Texture>>,
    mut meshes: ResMut<Assets<ShadowMesh>>,
    files: Res<VirtualFileSystem>,
    settings: Res<ProjectSettings>,
) {
    sheets.update(
        &packed,
        (&mut textures, &mut meshes),
        &files,
        settings.pixels_per_meter,
    );
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

    use fresnel_assets::PackedAnimation;
    use fresnel_core::math::Vec3;

    use super::*;

    /// Pixels per meter of the tests: 10 pixels are half a meter.
    const PIXELS_PER_METER: f32 = 20.0;
    const PAGE: SpritePage = SpritePage::from_index(3);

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
            shadow_mesh: false,
            model: None,
            decals: None,
            decal: false,
            flattens: false,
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
        SpriteSheet::new(
            "test".to_owned(),
            &packed(),
            &[PAGE],
            PIXELS_PER_METER,
            None,
        )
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
    fn a_turned_model_is_seen_from_the_direction_its_front_faces() {
        let sheet = sheet();
        // The model faces -Y in its file, direction 2 of 4; each quarter turn counterclockwise lowers it by one.
        for (turns, expected) in [(0, 2), (1, 1), (2, 0), (3, 3)] {
            assert_eq!(
                shown(&sheet, 0.0, Turn::new(turns).heading()).0,
                expected,
                "{turns}"
            );
        }
    }

    #[test]
    fn the_model_is_turned_as_the_direction_shown_shows_it() {
        let sheet = sheet();
        let walk = walk(&sheet);
        // A turned model's mesh turns as `Turn` turns its collision: by its quarter turns.
        for turns in 0..4 {
            let rotation = walk.model_rotation(Turn::new(turns).heading());
            let expected = Turn::new(turns).apply(Vec3::X);
            let turned = Vec3::new(rotation.cos(), rotation.sin(), 0.0);
            assert!(turned.abs_diff_eq(expected, 1.0e-6), "{turns}: {turned}");
        }
        // Facing +Y (heading 0), its back to the camera of the file: half a turn. A heading between two directions
        // turns it as the nearest shows it.
        assert!((walk.model_rotation(0.0) - PI).abs() < 1.0e-6);
        assert!((walk.model_rotation(FRAC_PI_4 + 0.01) - FRAC_PI_2).abs() < 1.0e-6);
    }

    #[test]
    fn a_frame_is_cut_from_its_page_and_stands_on_its_anchor() {
        let sheet = sheet();
        let sprite = walk(&sheet).sprite(0.125, FRAC_PI_2).expect("shows");
        assert_eq!(sprite.material, SpriteMaterial::Packed(PAGE));
        // Frame 1 of direction 1: 10 × 20 pixels at (10, 20) of a 40 × 80 page.
        assert_eq!(sprite.region.min, Vec2::new(0.25, 0.25));
        assert_eq!(sprite.region.max, Vec2::new(0.5, 0.5));
        assert_eq!(sprite.size, Vec2::new(0.5, 1.0));
        // 5 pixels from the left, 15 from the top: 5 from the bottom.
        assert_eq!(sprite.anchor, Vec2::new(0.5, 0.25));
        assert_eq!(sprite.tint, Color::WHITE);
        assert_eq!(sprite.depth_range_m, Vec2::new(-1.0, 1.0));
    }

    #[test]
    fn a_page_is_listed_once() {
        let mut pages = Vec::new();
        let layers = |first: u32| SheetPage {
            layers: SpriteLayer::ALL.map(|layer| Handle::from_index(first + layer as u32)),
            takes_decals: true,
        };
        let first = page_of(&mut pages, layers(0));
        let second = page_of(&mut pages, layers(5));
        assert_eq!(page_of(&mut pages, layers(0)), first, "made again");
        assert_eq!((first.index(), second.index(), pages.len()), (0, 1, 2));
    }

    #[test]
    fn empty_frames_and_frames_without_a_page_show_nothing() {
        let mut packed = packed();
        packed.animations[0].frames[0][1].size_px = (0, 0);
        let sheet = SpriteSheet::new("test".to_owned(), &packed, &[PAGE], PIXELS_PER_METER, None);
        assert!(walk(&sheet).sprite(0.125, 0.0).is_none(), "empty");
        assert!(walk(&sheet).sprite(0.0, 0.0).is_some());
        let without_pages =
            SpriteSheet::new("test".to_owned(), &packed, &[], PIXELS_PER_METER, None);
        assert!(walk(&without_pages).sprite(0.0, 0.0).is_none(), "no page");
    }
}
