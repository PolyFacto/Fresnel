//! The demo's textures, drawn in code: an atlas of creatures, and a stone pillar.

use fresnel_core::math::Vec2;
use fresnel_render::{Error, Texture, TextureRegion};

/// Side of a creature's cell in the atlas, in pixels.
const CREATURE_SIDE_PX: u32 = 32;
/// Radius of a creature's body, in pixels from the center of its cell.
const BODY_RADIUS_PX: f32 = 14.0;
/// Width of the darker rim around a creature's body, in pixels.
const RIM_PX: f32 = 2.0;
/// Radius of a creature's eye, in pixels.
const EYE_RADIUS_PX: f32 = 3.5;
/// Radius of a pupil, in pixels.
const PUPIL_RADIUS_PX: f32 = 1.5;
/// Centers of the eyes, in pixels from the top-left corner of the cell.
const EYES_PX: [Vec2; 2] = [Vec2::new(11.0, 13.0), Vec2::new(21.0, 13.0)];

/// The creatures' colors, sRGB: one cell of the atlas each.
const CREATURE_COLORS: [[u8; 3]; 4] = [
    [90, 200, 120],
    [240, 170, 60],
    [110, 150, 250],
    [230, 90, 140],
];
/// Rim of the bodies, as a fraction of the body's color.
const RIM_SHADE: f32 = 0.55;
/// Eyes and pupils, sRGB.
const EYE_WHITE: [u8; 3] = [245, 245, 240];
const PUPIL: [u8; 3] = [20, 20, 30];

/// Size of the pillar's texture, in pixels.
const PILLAR_WIDTH_PX: u32 = 32;
const PILLAR_HEIGHT_PX: u32 = 96;
/// Rows of pixels per stone of the pillar.
const STONE_HEIGHT_PX: u32 = 16;
/// Columns of pixels left transparent on each side of the pillar.
const PILLAR_MARGIN_PX: u32 = 4;
/// Stone and mortar of the pillar, sRGB.
const STONE: [u8; 3] = [150, 145, 135];
const MORTAR: [u8; 3] = [90, 85, 80];

/// Fully opaque and fully transparent alpha values.
const OPAQUE: u8 = u8::MAX;
const TRANSPARENT: u8 = 0;

/// Creatures in the atlas.
pub const CREATURE_KINDS: usize = CREATURE_COLORS.len();

/// The creatures' atlas: one square cell per color of [`CREATURE_COLORS`], side by side.
pub fn creature_atlas() -> Result<Texture, Error> {
    let width = CREATURE_SIDE_PX * CREATURE_KINDS as u32;
    Texture::from_fn(width, CREATURE_SIDE_PX, |x, y| {
        let kind = (x / CREATURE_SIDE_PX) as usize;
        creature_pixel(CREATURE_COLORS[kind], x % CREATURE_SIDE_PX, y)
    })
}

/// The region of the creature `kind` in [`creature_atlas`].
pub fn creature_region(kind: usize) -> TextureRegion {
    let cell_width = 1.0 / CREATURE_KINDS as f32;
    TextureRegion {
        min: Vec2::new(kind as f32 * cell_width, 0.0),
        max: Vec2::new((kind + 1) as f32 * cell_width, 1.0),
    }
}

/// A pixel of a creature of `color`, at (`x`, `y`) of its cell: a round body with a darker rim and two eyes.
fn creature_pixel(color: [u8; 3], x: u32, y: u32) -> [u8; 4] {
    let pixel = Vec2::new(x as f32, y as f32) + 0.5;
    let center = Vec2::splat(CREATURE_SIDE_PX as f32 / 2.0);
    let rim = color.map(|channel| (f32::from(channel) * RIM_SHADE) as u8);
    let distance = pixel.distance(center);
    if distance > BODY_RADIUS_PX {
        // Outside: transparent, with the rim's color for the GPU to blend the edge with.
        return with_alpha(rim, TRANSPARENT);
    }
    let eye = EYES_PX
        .iter()
        .map(|eye| pixel.distance(*eye))
        .fold(f32::MAX, f32::min);
    let rgb = if eye <= PUPIL_RADIUS_PX {
        PUPIL
    } else if eye <= EYE_RADIUS_PX {
        EYE_WHITE
    } else if distance > BODY_RADIUS_PX - RIM_PX {
        rim
    } else {
        color
    };
    with_alpha(rgb, OPAQUE)
}

/// A stone pillar: stacked stones with mortar between them, transparent margins on the sides.
pub fn pillar() -> Result<Texture, Error> {
    let stone_columns = PILLAR_MARGIN_PX..PILLAR_WIDTH_PX - PILLAR_MARGIN_PX;
    Texture::from_fn(PILLAR_WIDTH_PX, PILLAR_HEIGHT_PX, |x, y| {
        if !stone_columns.contains(&x) {
            return with_alpha(MORTAR, TRANSPARENT);
        }
        let is_mortar =
            y % STONE_HEIGHT_PX == 0 || x == stone_columns.start || x == stone_columns.end - 1;
        with_alpha(if is_mortar { MORTAR } else { STONE }, OPAQUE)
    })
}

fn with_alpha([red, green, blue]: [u8; 3], alpha: u8) -> [u8; 4] {
    [red, green, blue, alpha]
}
