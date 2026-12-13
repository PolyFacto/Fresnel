//! The mipmaps of atlas pages (ADR 0048): each level half the previous one's width and height, each layer filtered
//! as what it means, and every pixel the model does not cover filled from the nearest one it covers. Frames
//! rendered larger than they are packed are reduced the same way (ADR 0049).
//!
//! - **Coverage** (the albedo's alpha) is averaged: a pixel of a smaller level is covered by the share of its four
//!   pixels the model covers.
//! - **Colors, depth, material and emission** are averaged over the covered pixels only, so that the empty
//!   space around the model never blends into its edges. sRGB-encoded colors are averaged as linear light.
//! - **Normals** are averaged as directions over the covered pixels, then made unit again.
//! - **Empty pixels** of every level and layer near the model (the albedo's color, not its alpha) take the values
//!   of the nearest covered pixel, so that filtering at the model's edges reads only its own values, and block
//!   compression spends its few values on the model (ADR 0041). Farther pixels are left uniform, which block
//!   compression encodes fast.

use fresnel_assets::{BLOCK_SIDE_PX, SpriteLayer};
use fresnel_core::math::Vec3;

use crate::compress::{self, COVERED_ALPHA};
use crate::image::Image;

/// Where an albedo pixel's alpha is, after red, green and blue.
const ALBEDO_ALPHA_CHANNEL: usize = 3;
/// Pixels of a level averaged into one pixel of the next: two by two.
const SCALE: usize = 2;
/// How far from the model empty pixels are filled, in pixels, diagonal steps counting as one: every block holding
/// a pixel next to the model, which filtering reads, is filled whole.
const FILL_RADIUS_PX: u32 = BLOCK_SIDE_PX;
/// Steps from a pixel to its eight neighbors: the nearest covered pixel is searched by rings around the model.
const NEIGHBORS: [(isize, isize); 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (-1, 0),
    (1, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
];

/// One level of a layer's page: the values of its pixels, from 0 to 1, row after row from the top left corner,
/// each pixel's channels side by side, in the order of the layer's rendered format.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Level {
    /// Width and height, in pixels.
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Channels of a pixel.
    pub(crate) channels: usize,
    pub(crate) values: Vec<f32>,
}

/// How much of each pixel of each level of a page the model covers, from 0 to 1, read from its albedo page.
#[derive(Debug)]
pub(crate) struct Coverage {
    levels: Vec<Vec<f32>>,
}

impl Coverage {
    /// The coverage of `levels` levels of the page whose albedo is `albedo`: its alpha, then the mean of each
    /// two by two pixels.
    pub(crate) fn of(albedo: &Image, levels: u32) -> Self {
        let (width, height) = albedo.size();
        Self::of_alpha(width, height, &albedo.alpha(), levels)
    }

    /// The coverage of `levels` levels of an image of `width` × `height` pixels whose albedo's alpha is `alpha`,
    /// row after row.
    pub(crate) fn of_alpha(width: u32, height: u32, alpha: &[u8], levels: u32) -> Self {
        let mut coverage = Level {
            width,
            height,
            channels: 1,
            values: alpha
                .iter()
                .map(|&alpha| f32::from(alpha) / f32::from(u8::MAX))
                .collect(),
        };
        let mut all = Vec::with_capacity(levels as usize);
        for _ in 1..levels {
            let next = coverage.reduce(|pixels| {
                let sum: f32 = pixels.iter().map(|&pixel| coverage.values[pixel]).sum();
                vec![sum / pixels.len() as f32]
            });
            all.push(std::mem::replace(&mut coverage, next).values);
        }
        all.push(coverage.values);
        Self { levels: all }
    }

    /// How much of each pixel of `level` the model covers, row after row.
    pub(crate) fn level(&self, level: usize) -> &[f32] {
        &self.levels[level]
    }

    /// Levels it covers.
    pub(crate) fn levels(&self) -> usize {
        self.levels.len()
    }
}

/// The levels of `page`, a page of `layer` whose coverage is `coverage`: the page then its mipmaps, as many as
/// `coverage` has levels, each with its empty pixels filled.
pub(crate) fn levels(page: &Image, layer: SpriteLayer, coverage: &Coverage) -> Vec<Level> {
    let mut level = Level::of(page);
    fill_uncovered(&mut level, layer, coverage.level(0));
    let mut levels = vec![level];
    for index in 1..coverage.levels() {
        let previous = levels.last().expect("the full size is first");
        let mut level = downsample(previous, layer, coverage.level(index - 1));
        fill_uncovered(&mut level, layer, coverage.level(index));
        levels.push(level);
    }
    levels
}

/// What the albedo's alpha of a reduced frame holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Alpha {
    /// Whether the model covers the pixel, 0 or 1: a sprite's sharp silhouette.
    Sharp,
    /// How much of the pixel it covers, as averaged: a decal's graded edges (ADR 0081).
    Graded,
}

/// `frame`, a frame of `layer` rendered larger than it is packed, reduced to its packed size: as many times by
/// half as `coverage`, the frame's, has levels after the first, each layer filtered as mipmaps are. With a
/// [sharp](Alpha::Sharp) alpha, a pixel is covered where the model covers at least half of it, as the sprite
/// shader decides: the others are left empty, and the albedo's alpha is 0 or 1 again, so that silhouettes stay
/// sharp while edges inside the model are smoothed. With a [graded](Alpha::Graded) one, every pixel the model
/// covers at all keeps its share.
pub(crate) fn reduce(
    frame: &Image,
    layer: SpriteLayer,
    coverage: &Coverage,
    alpha: Alpha,
) -> Image {
    let mut level = Level::of(frame);
    for index in 1..coverage.levels() {
        level = downsample(&level, layer, coverage.level(index - 1));
    }
    let format = frame.format();
    let channels = level.channels;
    let mut values = Image::empty(format, level.width, level.height).values();
    let shares = coverage.level(coverage.levels() - 1);
    for (pixel, &share) in shares.iter().enumerate() {
        let is_kept = match alpha {
            Alpha::Sharp => share >= COVERED_ALPHA,
            Alpha::Graded => share > 0.0,
        };
        if is_kept {
            let place = pixel * channels;
            values[place..place + channels].copy_from_slice(level.pixel(pixel));
            if layer == SpriteLayer::Albedo && alpha == Alpha::Sharp {
                values[place + ALBEDO_ALPHA_CHANNEL] = 1.0;
            }
        }
    }
    Image::from_values(format, level.width, level.height, &values)
}

impl Level {
    /// The full size: `image`'s values.
    fn of(image: &Image) -> Self {
        let (width, height) = image.size();
        Self {
            width,
            height,
            channels: image.channels(),
            values: image.values(),
        }
    }

    /// The next level: each pixel made by `average` from the indices of the four pixels it covers.
    fn reduce(&self, average: impl Fn(&[usize]) -> Vec<f32>) -> Self {
        let (width, height) = (self.width as usize / SCALE, self.height as usize / SCALE);
        let source_width = self.width as usize;
        let mut values = Vec::with_capacity(width * height * self.channels);
        for y in 0..height {
            for x in 0..width {
                let pixels: [usize; SCALE * SCALE] = std::array::from_fn(|place| {
                    let (dx, dy) = (place % SCALE, place / SCALE);
                    (y * SCALE + dy) * source_width + x * SCALE + dx
                });
                values.extend(average(&pixels));
            }
        }
        Self {
            width: width as u32,
            height: height as u32,
            channels: self.channels,
            values,
        }
    }

    /// The values of `pixel`.
    fn pixel(&self, pixel: usize) -> &[f32] {
        &self.values[pixel * self.channels..(pixel + 1) * self.channels]
    }
}

/// The level after `level`, a level of `layer` whose coverage is `coverage`: each pixel the mean of the four it
/// covers, weighted by their coverage, as the module's documentation says. Pixels covering nothing are left at 0,
/// to be filled.
fn downsample(level: &Level, layer: SpriteLayer, coverage: &[f32]) -> Level {
    let is_srgb = compress::is_srgb(layer);
    level.reduce(|pixels| {
        let total: f32 = pixels.iter().map(|&pixel| coverage[pixel]).sum();
        let mut values = vec![0.0; level.channels];
        if total > 0.0 {
            if layer == SpriteLayer::Normal {
                let sum: Vec3 = pixels
                    .iter()
                    .map(|&pixel| normal(level.pixel(pixel)) * coverage[pixel])
                    .sum();
                let unit = sum.try_normalize().unwrap_or(Vec3::Z);
                values.copy_from_slice(&from_normal(unit));
            } else {
                for (channel, value) in values
                    .iter_mut()
                    .enumerate()
                    .take(filtered_channels(layer, level.channels))
                {
                    let sum: f32 = pixels
                        .iter()
                        .map(|&pixel| {
                            let value = level.pixel(pixel)[channel];
                            coverage[pixel] * if is_srgb { srgb_decode(value) } else { value }
                        })
                        .sum();
                    let mean = sum / total;
                    *value = if is_srgb { srgb_encode(mean) } else { mean };
                }
            }
        }
        if layer == SpriteLayer::Albedo {
            values[ALBEDO_ALPHA_CHANNEL] = total / pixels.len() as f32;
        }
        values
    })
}

/// Gives each pixel of `level`, a level of `layer`, that `coverage` leaves empty within [`FILL_RADIUS_PX`] of
/// the model the values of the nearest pixel it covers, counting diagonal steps as one: the filtered channels
/// only, so that the albedo stays transparent.
fn fill_uncovered(level: &mut Level, layer: SpriteLayer, coverage: &[f32]) {
    /// No covered pixel reached.
    const NONE: usize = usize::MAX;
    let (width, height) = (level.width as usize, level.height as usize);
    let mut nearest = vec![NONE; width * height];
    // The covered pixels, then ring after ring around them.
    let mut ring: Vec<usize> = (0..width * height)
        .filter(|&pixel| coverage[pixel] > 0.0)
        .collect();
    for &pixel in &ring {
        nearest[pixel] = pixel;
    }
    for _ in 0..FILL_RADIUS_PX {
        let mut next_ring = Vec::new();
        for &pixel in &ring {
            let (x, y) = (pixel % width, pixel / width);
            for (dx, dy) in NEIGHBORS {
                let (Some(x), Some(y)) = (x.checked_add_signed(dx), y.checked_add_signed(dy))
                else {
                    continue;
                };
                let neighbor = y * width + x;
                if x < width && y < height && nearest[neighbor] == NONE {
                    nearest[neighbor] = nearest[pixel];
                    next_ring.push(neighbor);
                }
            }
        }
        ring = next_ring;
    }
    let (channels, filled) = (level.channels, filtered_channels(layer, level.channels));
    for (pixel, &source) in nearest.iter().enumerate() {
        if source != pixel && source != NONE {
            level.values.copy_within(
                source * channels..source * channels + filled,
                pixel * channels,
            );
        }
    }
}

/// Channels of a pixel of `layer`, of `channels` in all, filtered as values: all but the albedo's alpha, which is
/// the coverage.
fn filtered_channels(layer: SpriteLayer, channels: usize) -> usize {
    if layer == SpriteLayer::Albedo {
        ALBEDO_ALPHA_CHANNEL
    } else {
        channels
    }
}

/// The unit normal of a pixel's three values, each mapped from [-1, 1] to [0, 1]; straight up where the values
/// hold no direction.
pub(crate) fn normal(values: &[f32]) -> Vec3 {
    let normal = Vec3::new(values[0], values[1], values[2]) * 2.0 - Vec3::ONE;
    normal.try_normalize().unwrap_or(Vec3::Z)
}

/// The three values of a unit normal, each mapped from [-1, 1] to [0, 1].
pub(crate) fn from_normal(normal: Vec3) -> [f32; 3] {
    (normal * 0.5 + Vec3::splat(0.5)).to_array()
}

/// The linear value of an sRGB-encoded one, both from 0 to 1 (IEC 61966-2-1).
fn srgb_decode(encoded: f32) -> f32 {
    if encoded <= SRGB_ENCODED_KNEE {
        encoded / SRGB_LINEAR_SLOPE
    } else {
        ((encoded + SRGB_OFFSET) / (1.0 + SRGB_OFFSET)).powf(SRGB_GAMMA)
    }
}

/// The sRGB encoding of a linear value, both from 0 to 1 (IEC 61966-2-1).
fn srgb_encode(linear: f32) -> f32 {
    if linear <= SRGB_ENCODED_KNEE / SRGB_LINEAR_SLOPE {
        linear * SRGB_LINEAR_SLOPE
    } else {
        (1.0 + SRGB_OFFSET) * linear.powf(SRGB_GAMMA.recip()) - SRGB_OFFSET
    }
}

/// The sRGB transfer function's constants: below the knee it is a line of this slope, above it a power curve.
const SRGB_ENCODED_KNEE: f32 = 0.04045;
const SRGB_LINEAR_SLOPE: f32 = 12.92;
const SRGB_OFFSET: f32 = 0.055;
const SRGB_GAMMA: f32 = 2.4;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::LayerFormat;

    /// Side of the test pages, in pixels, and their levels: 4 × 4, then 2 × 2.
    const SIDE_PX: u32 = 4;
    const LEVELS: u32 = 2;
    /// Largest difference between values taken as equal: rounding of 8-bit values.
    const TOLERANCE: f32 = 1e-3;
    /// Channels of an albedo pixel, red, green, blue then alpha.
    const ALBEDO_CHANNELS: usize = 4;

    /// An albedo page covered where `is_covered(x, y)`, of color `color(x, y)` there, transparent black elsewhere.
    fn albedo(is_covered: impl Fn(u32, u32) -> bool, color: impl Fn(u32, u32) -> u8) -> Image {
        Image::from_fn(
            LayerFormat::of(SpriteLayer::Albedo),
            SIDE_PX,
            SIDE_PX,
            |x, y| {
                if is_covered(x, y) {
                    let value = color(x, y);
                    vec![value, value, value, u8::MAX]
                } else {
                    vec![0; 4]
                }
            },
        )
    }

    /// An ORM page of `value(x, y)` in every channel.
    fn orm(value: impl Fn(u32, u32) -> u8) -> Image {
        Image::from_fn(
            LayerFormat::of(SpriteLayer::Orm),
            SIDE_PX,
            SIDE_PX,
            |x, y| vec![value(x, y); 3],
        )
    }

    /// Covered on the left column only.
    fn left_column(x: u32, _: u32) -> bool {
        x == 0
    }

    fn assert_close(found: f32, expected: f32) {
        assert!(
            (found - expected).abs() < TOLERANCE,
            "{found} where {expected} was expected"
        );
    }

    #[test]
    fn coverage_is_the_alpha_then_the_share_of_each_four_pixels() {
        let coverage = Coverage::of(&albedo(left_column, |_, _| 0), LEVELS);
        assert_eq!(coverage.levels(), 2);
        assert_eq!(coverage.level(0)[..SIDE_PX as usize], [1.0, 0.0, 0.0, 0.0]);
        // Each pixel of the left column of the second level covers two covered pixels and two empty ones.
        assert_eq!(coverage.level(1), [0.5, 0.0, 0.5, 0.0]);
    }

    #[test]
    fn values_are_averaged_over_covered_pixels_only() {
        let coverage = Coverage::of(&albedo(left_column, |_, _| 0), LEVELS);
        // 51 (0.2) where covered, 230 (0.9) where empty: the empty pixels' values must not blend in.
        let page = orm(|x, y| if left_column(x, y) { 51 } else { 230 });
        let levels = levels(&page, SpriteLayer::Orm, &coverage);
        assert_eq!(levels.len(), 2);
        assert_eq!((levels[1].width, levels[1].height), (2, 2));
        for value in &levels[1].values {
            assert_close(*value, 0.2);
        }
    }

    #[test]
    fn colors_are_averaged_as_light() {
        // A covered column of black over white: their mean is half the light, brighter than half the encoding.
        let page = albedo(|x, _| x < 2, |_, y| if y % 2 == 0 { 0 } else { u8::MAX });
        let coverage = Coverage::of(&page, LEVELS);
        let levels = levels(&page, SpriteLayer::Albedo, &coverage);
        let pixel = levels[1].pixel(0);
        assert_close(pixel[0], srgb_encode(0.5));
        assert_close(pixel[ALBEDO_ALPHA_CHANNEL], 1.0);
    }

    #[test]
    fn normals_are_averaged_as_directions() {
        let coverage = Coverage::of(&albedo(|_, _| true, |_, _| 0), LEVELS);
        // Facing +X on even columns, +Y on odd ones: their mean faces between them, a unit vector.
        let page = Image::from_fn(
            LayerFormat::of(SpriteLayer::Normal),
            SIDE_PX,
            SIDE_PX,
            |x, _| {
                let normal = if x % 2 == 0 { Vec3::X } else { Vec3::Y };
                from_normal(normal)
                    .iter()
                    .flat_map(|&value| ((value * f32::from(u16::MAX)).round() as u16).to_be_bytes())
                    .collect()
            },
        );
        let levels = levels(&page, SpriteLayer::Normal, &coverage);
        let mean = normal(levels[1].pixel(0));
        let expected = Vec3::new(1.0, 1.0, 0.0).normalize();
        assert!(mean.angle_between(expected) < TOLERANCE, "{mean}");
    }

    #[test]
    fn empty_pixels_take_the_nearest_covered_ones_values() {
        // Covered at two opposite corners, 0.2 at the top left and 0.6 at the bottom right.
        let corners = |x: u32, y: u32| (x, y) == (0, 0) || (x, y) == (3, 3);
        let page = orm(|x, _| if x == 0 { 51 } else { 153 });
        let coverage = Coverage::of(&albedo(corners, |_, _| 0), LEVELS);
        let level = &levels(&page, SpriteLayer::Orm, &coverage)[0];
        for (x, y) in [(1, 0), (0, 1), (1, 1)] {
            assert_close(level.pixel(y * SIDE_PX as usize + x)[0], 0.2);
        }
        for (x, y) in [(2, 3), (3, 2), (2, 2)] {
            assert_close(level.pixel(y * SIDE_PX as usize + x)[0], 0.6);
        }
    }

    #[test]
    fn empty_albedo_pixels_take_the_color_and_stay_transparent() {
        let page = albedo(left_column, |_, _| 102);
        let coverage = Coverage::of(&page, LEVELS);
        let levels = levels(&page, SpriteLayer::Albedo, &coverage);
        for (pixel, values) in levels[0]
            .values
            .as_chunks::<ALBEDO_CHANNELS>()
            .0
            .iter()
            .enumerate()
        {
            assert_close(values[0], 0.4);
            let alpha = if pixel % SIDE_PX as usize == 0 {
                1.0
            } else {
                0.0
            };
            assert_eq!(values[ALBEDO_ALPHA_CHANNEL], alpha);
        }
        for values in levels[1].values.as_chunks::<ALBEDO_CHANNELS>().0.iter() {
            assert_close(values[0], 0.4);
        }
    }

    #[test]
    fn frames_never_blend_into_each_other_at_any_level() {
        /// Two frames as the packer spaces them for three levels: the first ends 5 pixels from the left, the
        /// second starts on the next block's corner at least 8 pixels further, 16. Values 0.2 then 0.6.
        const LEVELS: u32 = 3;
        const FIRST_END: u32 = 5;
        const SECOND_START: u32 = 16;
        let (width, height) = (32, 16);
        let is_first = |x: u32| x < FIRST_END;
        let is_second = |x: u32| (SECOND_START..SECOND_START + FIRST_END).contains(&x);
        let page = Image::from_fn(LayerFormat::of(SpriteLayer::Orm), width, height, |x, _| {
            vec![if is_first(x) { 51 } else { 153 }; 3]
        });
        let albedo = Image::from_fn(
            LayerFormat::of(SpriteLayer::Albedo),
            width,
            height,
            |x, _| {
                let alpha = if is_first(x) || is_second(x) {
                    u8::MAX
                } else {
                    0
                };
                vec![0, 0, 0, alpha]
            },
        );
        let coverage = Coverage::of(&albedo, LEVELS);
        for (index, level) in (0..).zip(levels(&page, SpriteLayer::Orm, &coverage)) {
            // What filtering reads at each frame's edge: one pixel beyond it.
            let scale = 1 << index;
            let first = 0..FIRST_END.div_ceil(scale) + 1;
            let second = SECOND_START / scale - 1..(SECOND_START + FIRST_END).div_ceil(scale) + 1;
            for x in 0..level.width {
                let value = level.pixel(x as usize)[0];
                if first.contains(&x) {
                    assert_close(value, 0.2);
                }
                if second.contains(&x) {
                    assert_close(value, 0.6);
                }
            }
        }
    }

    /// A frame rendered twice as large as packed, 4 × 4 for 2 × 2: the top left packed pixel fully covered,
    /// half the top right one (its left column), a quarter of the bottom left one, none of the last.
    fn supersampled(x: u32, y: u32) -> bool {
        match (x / 2, y / 2) {
            (0, 0) => true,
            (1, 0) => x == 2,
            (0, 1) => (x, y) == (0, 2),
            _ => false,
        }
    }

    /// Asserts that `found` is `expected` stored in 8 bits.
    fn assert_stored(found: f32, expected: f32) {
        assert!(
            (found - expected).abs() <= 0.5 / f32::from(u8::MAX),
            "{found} where {expected} was expected"
        );
    }

    #[test]
    fn supersampled_frames_are_averaged_into_sharp_silhouettes() {
        // Black on even columns, white on odd ones.
        let frame = albedo(supersampled, |x, _| if x % 2 == 0 { 0 } else { u8::MAX });
        let packed = reduce(
            &frame,
            SpriteLayer::Albedo,
            &Coverage::of(&frame, LEVELS),
            Alpha::Sharp,
        );
        assert_eq!(packed.size(), (2, 2));
        // Covered where the model covers at least half the pixel, wholly.
        assert_eq!(packed.alpha(), [u8::MAX, u8::MAX, 0, 0]);
        let values = packed.values();
        // Black and white averaged as light; the half covered pixel is its covered black column alone.
        assert_stored(values[0], srgb_encode(0.5));
        assert_stored(values[ALBEDO_CHANNELS], 0.0);
        // A pixel the model covers a quarter of is empty: transparent black.
        assert_eq!(values[2 * ALBEDO_CHANNELS..3 * ALBEDO_CHANNELS], [0.0; 4]);
    }

    #[test]
    fn a_decals_supersampled_frame_keeps_its_graded_alpha() {
        let frame = albedo(supersampled, |_, _| u8::MAX);
        let packed = reduce(
            &frame,
            SpriteLayer::Albedo,
            &Coverage::of(&frame, LEVELS),
            Alpha::Graded,
        );
        // Every pixel keeps the share the model covers: all, half, a quarter, none.
        let quarter = u8::MAX / 4 + 1;
        assert_eq!(packed.alpha(), [u8::MAX, u8::MAX / 2 + 1, quarter, 0]);
    }

    #[test]
    fn supersampled_layers_leave_their_empty_pixels_empty() {
        let coverage = Coverage::of(&albedo(supersampled, |_, _| 0), LEVELS);
        // 0.2 where covered, 0.6 elsewhere: the empty pixels' values never blend in.
        let frame = Image::from_fn(
            LayerFormat::of(SpriteLayer::Depth),
            SIDE_PX,
            SIDE_PX,
            |x, y| {
                let value: u16 = if supersampled(x, y) { 13_107 } else { 39_321 };
                value.to_be_bytes().to_vec()
            },
        );
        let values = reduce(&frame, SpriteLayer::Depth, &coverage, Alpha::Sharp).values();
        // The empty pixels are the farthest depth.
        assert_eq!(values.len(), 4);
        for (found, expected) in values.into_iter().zip([0.2, 0.2, 1.0, 1.0]) {
            assert_close(found, expected);
        }
    }

    #[test]
    fn srgb_comes_back_through_its_encoding() {
        for linear in [0.0, 0.002, 0.18, 0.5, 1.0] {
            assert_close(srgb_decode(srgb_encode(linear)), linear);
        }
        assert_close(srgb_decode(1.0), 1.0);
    }
}
