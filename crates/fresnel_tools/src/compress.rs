//! Atlas pages and their mipmaps stored in the formats the GPU reads as they are, most of them block-compressed
//! (ADR 0041, ADR 0048), and what compression lost, measured on the pixels the model covers.
//!
//! How each layer is stored is decided in one place, [`LayerEncoding::of`]: per-asset pack settings
//! ([issue #73](https://github.com/PolyFacto/Fresnel/issues/73)) will override it there.

mod decode;
mod octahedral;

use fresnel_assets::{GpuImage, GpuImageFormat, SpriteLayer};
use fresnel_core::math::Vec2;
use intel_tex_2::{RSurface, RgbaSurface, bc4, bc7};

use crate::image::LayerFormat;
use crate::mipmap::{Coverage, Level, from_normal, normal};

/// Largest value of an 8-bit channel, the 1 of a normalized value.
const CHANNEL_MAX: f32 = u8::MAX as f32;
/// Channels the BC7 encoder takes per pixel.
const RGBA_CHANNELS: usize = 4;
const ALPHA_CHANNEL: usize = 3;
/// Channels of a rendered normal: X, Y and Z.
const NORMAL_CHANNELS: usize = 3;
/// A pixel is covered where its alpha, or its coverage, is at least this, as the sprite shader decides.
const COVERED_ALPHA: f32 = 0.5;

/// How a layer is stored on the GPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LayerEncoding {
    /// Colors and coverage, or values of three channels, in BC7: sRGB-encoded or linear.
    Bc7 {
        /// Whether its values are sRGB-encoded colors.
        is_srgb: bool,
    },
    /// Normals, mapped to two values ([`octahedral`]), uncompressed: BC5 would turn 10% of their pixels by more
    /// than 5° (ADR 0041).
    OctahedralRg8,
    /// One channel, in BC4.
    Bc4,
}

impl LayerEncoding {
    /// How `layer` is stored: colors in BC7 (1 byte per pixel), normals in two uncompressed bytes, depth in BC4
    /// (half a byte), chosen by measurement (ADR 0041).
    pub(crate) fn of(layer: SpriteLayer) -> Self {
        match layer {
            SpriteLayer::Albedo | SpriteLayer::Emission => Self::Bc7 { is_srgb: true },
            SpriteLayer::Orm => Self::Bc7 { is_srgb: false },
            SpriteLayer::Normal => Self::OctahedralRg8,
            SpriteLayer::Depth => Self::Bc4,
        }
    }

    /// Whether its values are sRGB-encoded colors.
    pub(crate) fn is_srgb(self) -> bool {
        self == Self::Bc7 { is_srgb: true }
    }

    /// The format of the images it gives.
    pub(crate) fn format(self) -> GpuImageFormat {
        match self {
            Self::Bc7 { is_srgb: true } => GpuImageFormat::Bc7Srgb,
            Self::Bc7 { is_srgb: false } => GpuImageFormat::Bc7,
            Self::OctahedralRg8 => GpuImageFormat::Rg8,
            Self::Bc4 => GpuImageFormat::Bc4,
        }
    }
}

/// `levels`, the levels of an atlas page of `layer` from the full size (their empty pixels filled, [`mipmap`]),
/// stored for the GPU, most layers block-compressed: the sides of each are whole blocks, as the packer lays pages
/// out.
///
/// [`mipmap`]: crate::mipmap
pub(crate) fn compress(levels: &[Level], layer: SpriteLayer) -> GpuImage {
    let encoding = LayerEncoding::of(layer);
    let data = levels
        .iter()
        .flat_map(|level| compress_level(level, encoding))
        .collect();
    let level_count = u32::try_from(levels.len()).expect("a few levels");
    GpuImage::new(
        encoding.format(),
        levels[0].width,
        levels[0].height,
        level_count,
        data,
    )
    .expect("pages are whole blocks at every level, and every pixel or block is written")
}

/// The blocks, or pixels, of `level` stored in `encoding`.
fn compress_level(level: &Level, encoding: LayerEncoding) -> Vec<u8> {
    let (width, height, values) = (level.width, level.height, &level.values);
    match encoding {
        LayerEncoding::Bc7 { .. } => {
            let has_alpha = level.channels == RGBA_CHANNELS;
            let pixels = to_rgba(values, level.channels);
            // The encoder's `basic` effort: its `slow` one gains at most 0.6 dB on the test model, in three
            // times the time (ADR 0041).
            let settings = if has_alpha {
                bc7::alpha_basic_settings()
            } else {
                bc7::opaque_basic_settings()
            };
            bc7::compress_blocks(
                &settings,
                &RgbaSurface {
                    data: &pixels,
                    width,
                    height,
                    stride: width * RGBA_CHANNELS as u32,
                },
            )
        }
        LayerEncoding::OctahedralRg8 => values
            .as_chunks::<NORMAL_CHANNELS>()
            .0
            .iter()
            .flat_map(|values| octahedral::encode(normal(values)).to_array().map(to_byte))
            .collect(),
        LayerEncoding::Bc4 => {
            let pixels: Vec<u8> = values.iter().map(|&value| to_byte(value)).collect();
            bc4::compress_blocks(&RSurface {
                data: &pixels,
                width,
                height,
                stride: width,
            })
        }
    }
}

/// The pixels of `level` of `image`, a page of `layer`, as the GPU decodes them and in the values of the layer's
/// rendered format: its channels, from 0 to 1, normals unfolded back into three values mapped from [-1, 1].
pub(crate) fn decompress(image: &GpuImage, layer: SpriteLayer, level: u32) -> Vec<f32> {
    let decoded = decode::decode(image, level);
    let stored_channels = decode::channels(image.format());
    let channels = LayerFormat::of(layer).channels();
    let pixels = decoded.chunks_exact(stored_channels);
    match LayerEncoding::of(layer) {
        LayerEncoding::OctahedralRg8 => pixels
            .flat_map(|values| from_normal(octahedral::decode(Vec2::new(values[0], values[1]))))
            .collect(),
        LayerEncoding::Bc7 { .. } | LayerEncoding::Bc4 => pixels
            .flat_map(|values| values[..channels].iter().copied())
            .collect(),
    }
}

/// What compression lost in a layer, over the covered pixels of every level of its pages.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Loss {
    /// Errors measured: one per channel of a color, one per pixel of a normal or a depth.
    count: u64,
    sum: f64,
    sum_of_squares: f64,
    max: f64,
    /// Pixels whose coverage changed: their alpha crossed one half (albedo only).
    pub(crate) coverage_changes: u64,
}

impl Loss {
    /// Adds what compressing `levels`, the levels of a page of `layer` whose coverage is `coverage`, into
    /// `compressed` lost: color channels from 0 to 1, normals in degrees, depth in the layer's values from 0 to 1.
    /// A pixel is measured where at least half of it is covered.
    pub(crate) fn measure(
        &mut self,
        layer: SpriteLayer,
        levels: &[Level],
        compressed: &GpuImage,
        coverage: &Coverage,
    ) {
        for (index, level) in (0..).zip(levels) {
            let decoded = decompress(compressed, layer, index);
            let is_covered: Vec<bool> = coverage
                .level(index as usize)
                .iter()
                .map(|&covered| covered >= COVERED_ALPHA)
                .collect();
            self.measure_level(layer, level, &decoded, &is_covered);
        }
    }

    /// Adds what compressing `level`, a level of `layer` whose covered pixels are `coverage`, into `decoded`
    /// lost.
    fn measure_level(
        &mut self,
        layer: SpriteLayer,
        level: &Level,
        decoded: &[f32],
        coverage: &[bool],
    ) {
        let channels = level.channels;
        let pixels = level
            .values
            .chunks_exact(channels)
            .zip(decoded.chunks_exact(channels))
            .zip(coverage);
        match LayerEncoding::of(layer) {
            LayerEncoding::Bc7 { .. } => {
                for ((original, decoded), &is_covered) in pixels {
                    let has_alpha = channels == RGBA_CHANNELS;
                    if has_alpha && is_covered != (decoded[ALPHA_CHANNEL] >= COVERED_ALPHA) {
                        self.coverage_changes += 1;
                    }
                    if is_covered {
                        for (original, decoded) in original.iter().zip(decoded).take(ALPHA_CHANNEL)
                        {
                            self.add(f64::from((original - decoded).abs()));
                        }
                    }
                }
            }
            LayerEncoding::OctahedralRg8 => {
                for ((original, decoded), &is_covered) in pixels {
                    if is_covered {
                        let angle = normal(original).angle_between(normal(decoded));
                        self.add(f64::from(angle.to_degrees()));
                    }
                }
            }
            LayerEncoding::Bc4 => {
                for ((original, decoded), &is_covered) in pixels {
                    if is_covered {
                        self.add(f64::from((original[0] - decoded[0]).abs()));
                    }
                }
            }
        }
    }

    fn add(&mut self, error: f64) {
        self.count += 1;
        self.sum += error;
        self.sum_of_squares += error * error;
        self.max = self.max.max(error);
    }

    /// The mean error.
    pub(crate) fn mean(&self) -> f64 {
        self.sum / self.count.max(1) as f64
    }

    /// The largest error.
    pub(crate) fn max(&self) -> f64 {
        self.max
    }

    /// The peak signal-to-noise ratio of values from 0 to 1, in decibels: above 40, losses are hard to see.
    pub(crate) fn psnr_db(&self) -> f64 {
        /// Decibels per decade of the power ratio.
        const DECIBELS: f64 = 10.0;
        let mean_square = self.sum_of_squares / self.count.max(1) as f64;
        -DECIBELS * mean_square.log10()
    }
}

/// `values` of `channels` per pixel as RGBA bytes, opaque where they have no alpha.
fn to_rgba(values: &[f32], channels: usize) -> Vec<u8> {
    values
        .chunks_exact(channels)
        .flat_map(|pixel| {
            std::array::from_fn::<u8, RGBA_CHANNELS, _>(|channel| {
                pixel.get(channel).map_or(u8::MAX, |&value| to_byte(value))
            })
        })
        .collect()
}

/// A value from 0 to 1 as the nearest byte.
fn to_byte(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * CHANNEL_MAX).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::Image;
    use crate::mipmap;

    /// Side of the test pages, in pixels: several blocks, at every level.
    const SIDE_PX: u32 = 32;
    /// Levels of the test pages, as sprites are packed.
    const LEVELS: u32 = 3;

    /// A page of `layer` whose pixels vary smoothly, with a few sharp edges: what renders give.
    fn page(layer: SpriteLayer) -> Image {
        let format = LayerFormat::of(layer);
        let bytes = format.bytes_per_pixel() / LayerFormat::of(layer).channels();
        Image::from_fn(format, SIDE_PX, SIDE_PX, |x, y| {
            (0..LayerFormat::of(layer).channels())
                .flat_map(|channel| {
                    let value = match (layer, channel) {
                        (SpriteLayer::Albedo, 3) => {
                            if x + y > SIDE_PX / 3 {
                                1.0
                            } else {
                                0.0
                            }
                        }
                        _ => {
                            let wave = (x as f32 * 0.2 + channel as f32).sin() * 0.25
                                + (y as f32 * 0.15).cos() * 0.25;
                            let step = if x > SIDE_PX / 2 { 0.1 } else { 0.0 };
                            0.5 + wave * 0.8 + step
                        }
                    };
                    let value = value.clamp(0.0, 1.0);
                    if bytes == 2 {
                        ((value * f32::from(u16::MAX)) as u16)
                            .to_be_bytes()
                            .to_vec()
                    } else {
                        vec![(value * CHANNEL_MAX) as u8]
                    }
                })
                .collect()
        })
    }

    /// The levels of the test page of `layer`, and their coverage.
    fn levels(layer: SpriteLayer) -> (Vec<Level>, Coverage) {
        let coverage = Coverage::of(&page(SpriteLayer::Albedo), LEVELS);
        (mipmap::levels(&page(layer), layer, &coverage), coverage)
    }

    /// Compresses the test page of `layer` and measures what was lost, over the pixels the test albedo covers.
    fn loss(layer: SpriteLayer) -> Loss {
        let (levels, coverage) = levels(layer);
        let compressed = compress(&levels, layer);
        assert_eq!(compressed.format(), LayerEncoding::of(layer).format());
        assert_eq!(
            (compressed.width(), compressed.height(), compressed.levels()),
            (SIDE_PX, SIDE_PX, LEVELS)
        );
        let mut loss = Loss::default();
        loss.measure(layer, &levels, &compressed, &coverage);
        loss
    }

    /// The encoder and the decoder agree on every mode and partition they use: a smooth image comes back close.
    #[test]
    fn colors_come_back_close_to_the_original() {
        /// Lowest PSNR accepted for the test pages, in decibels: far below what agreeing codecs give, far
        /// above what a misread mode or partition gives.
        const LEAST_PSNR_DB: f64 = 35.0;
        for layer in [SpriteLayer::Albedo, SpriteLayer::Orm, SpriteLayer::Emission] {
            let loss = loss(layer);
            assert!(
                loss.psnr_db() > LEAST_PSNR_DB,
                "{layer:?}: {} dB",
                loss.psnr_db()
            );
        }
    }

    #[test]
    fn coverage_survives_compression() {
        let loss = loss(SpriteLayer::Albedo);
        assert_eq!(loss.coverage_changes, 0);
    }

    #[test]
    fn normals_and_depth_come_back_close_to_the_original() {
        /// Largest mean errors accepted: a few 8-bit steps.
        const MOST_MEAN_DEGREES: f64 = 1.5;
        const MOST_MEAN_DEPTH: f64 = 3.0 / 255.0;
        let normal = loss(SpriteLayer::Normal);
        assert!(normal.mean() < MOST_MEAN_DEGREES, "{}°", normal.mean());
        let depth = loss(SpriteLayer::Depth);
        assert!(depth.mean() < MOST_MEAN_DEPTH, "{}", depth.mean());
    }

    #[test]
    fn the_same_page_compresses_into_the_same_bytes() {
        for layer in SpriteLayer::ALL {
            let (levels, _) = levels(layer);
            assert_eq!(
                compress(&levels, layer),
                compress(&levels, layer),
                "{layer:?}"
            );
        }
    }
}
