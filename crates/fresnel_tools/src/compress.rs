//! Atlas pages stored in the formats the GPU reads as they are, most of them block-compressed (ADR 0041), and
//! what compression lost, measured on the pixels the model covers.
//!
//! How each layer is stored is decided in one place, [`LayerEncoding::of`]: per-asset pack settings
//! ([issue #73](https://github.com/PolyFacto/Fresnel/issues/73)) will override it there.

mod decode;
mod octahedral;

use fresnel_assets::{BLOCK_SIDE_PX, GpuImage, GpuImageFormat, SpriteLayer};
use fresnel_core::math::{Vec2, Vec3};
use intel_tex_2::{RSurface, RgbaSurface, bc4, bc7};

use crate::image::{Image, LayerFormat};

/// Largest value of an 8-bit channel, the 1 of a normalized value.
const CHANNEL_MAX: f32 = u8::MAX as f32;
/// Channels the BC7 encoder takes per pixel.
const RGBA_CHANNELS: usize = 4;
const ALPHA_CHANNEL: usize = 3;
/// Channels of a rendered normal: X, Y and Z.
const NORMAL_CHANNELS: usize = 3;
/// A pixel is covered where its alpha is at least this, as the sprite shader decides.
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

/// `page`, an atlas page of `layer` whose covered pixels are `coverage`, stored for the GPU, most layers
/// block-compressed: its sides are whole blocks, as the packer lays pages out.
///
/// Outside the albedo, pixels the model does not cover hold no meaning: each takes the mean of the covered pixels
/// of its block, so that the block's few values all go to the model (an empty pixel's normal or far depth next to
/// the model would otherwise take most of them).
pub(crate) fn compress(page: &Image, layer: SpriteLayer, coverage: &[bool]) -> GpuImage {
    let encoding = LayerEncoding::of(layer);
    let (width, height) = page.size();
    let mut values = page.values();
    if layer != SpriteLayer::Albedo {
        fill_uncovered(&mut values, page.channels(), width, coverage);
    }
    let data = match encoding {
        LayerEncoding::Bc7 { .. } => {
            let has_alpha = page.channels() == RGBA_CHANNELS;
            let pixels = to_rgba(&values, page.channels());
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
        LayerEncoding::OctahedralRg8 => normals(&values)
            .flat_map(|normal| octahedral::encode(normal).to_array().map(to_byte))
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
    };
    GpuImage::new(encoding.format(), width, height, data)
        .expect("pages are whole blocks, and every pixel or block is written")
}

/// The pixels of `image`, a page of `layer`, as the GPU decodes them and in the values of the layer's rendered
/// format: its channels, from 0 to 1, normals unfolded back into three values mapped from [-1, 1].
pub(crate) fn decompress(image: &GpuImage, layer: SpriteLayer) -> Vec<f32> {
    let decoded = decode::decode(image);
    let stored_channels = decode::channels(image.format());
    let channels = LayerFormat::of(layer).channels();
    let pixels = decoded.chunks_exact(stored_channels);
    match LayerEncoding::of(layer) {
        LayerEncoding::OctahedralRg8 => pixels
            .flat_map(|values| {
                let normal = octahedral::decode(Vec2::new(values[0], values[1]));
                (normal * 0.5 + Vec3::splat(0.5)).to_array()
            })
            .collect(),
        LayerEncoding::Bc7 { .. } | LayerEncoding::Bc4 => pixels
            .flat_map(|values| values[..channels].iter().copied())
            .collect(),
    }
}

/// Which pixels of an atlas page the model covers, read from its albedo page: the pixels the quality is
/// measured on, since the others show nothing.
pub(crate) fn coverage(albedo: &Image) -> Vec<bool> {
    albedo
        .values()
        .as_chunks::<RGBA_CHANNELS>()
        .0
        .iter()
        .map(|pixel| pixel[ALPHA_CHANNEL] >= COVERED_ALPHA)
        .collect()
}

/// What compression lost in a layer, over the covered pixels of its pages.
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
    /// Adds what compressing `source`, a page of `layer` whose covered pixels are `coverage`, into `compressed`
    /// lost: color channels from 0 to 1, normals in degrees, depth in the layer's values from 0 to 1.
    pub(crate) fn measure(
        &mut self,
        layer: SpriteLayer,
        source: &Image,
        compressed: &GpuImage,
        coverage: &[bool],
    ) {
        let channels = source.channels();
        let original = source.values();
        let decoded = decompress(compressed, layer);
        let pixels = original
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

/// Gives each pixel of `values` (`channels` per pixel, `width` pixels per row) that `coverage` does not cover the
/// mean of the covered pixels of its block; pixels of blocks covering nothing are left.
fn fill_uncovered(values: &mut [f32], channels: usize, width: u32, coverage: &[bool]) {
    let side = BLOCK_SIDE_PX as usize;
    let width = width as usize;
    let height = coverage.len() / width;
    for top in (0..height).step_by(side) {
        for left in (0..width).step_by(side) {
            let pixels: Vec<usize> = (top..top + side)
                .flat_map(|y| (left..left + side).map(move |x| y * width + x))
                .collect();
            let covered = pixels.iter().filter(|&&pixel| coverage[pixel]);
            let count = covered.clone().count();
            if count == 0 || count == pixels.len() {
                continue;
            }
            let mut mean = vec![0.0; channels];
            for &pixel in covered {
                for (sum, value) in mean.iter_mut().zip(&values[pixel * channels..]) {
                    *sum += value / count as f32;
                }
            }
            for &pixel in pixels.iter().filter(|&&pixel| !coverage[pixel]) {
                values[pixel * channels..(pixel + 1) * channels].copy_from_slice(&mean);
            }
        }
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

/// The normals of a normal page's values: three per pixel, each mapped from [-1, 1] to [0, 1].
fn normals(values: &[f32]) -> impl Iterator<Item = Vec3> {
    values
        .as_chunks::<NORMAL_CHANNELS>()
        .0
        .iter()
        .map(|values| normal(values))
}

/// The normal of a pixel's three values, mapped from [-1, 1] to [0, 1]; straight up where the pixel holds none
/// (between frames, where every value is 0).
fn normal(values: &[f32]) -> Vec3 {
    let normal = Vec3::new(values[0], values[1], values[2]) * 2.0 - Vec3::ONE;
    normal.try_normalize().unwrap_or(Vec3::Z)
}

/// A value from 0 to 1 as the nearest byte.
fn to_byte(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * CHANNEL_MAX).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Side of the test pages, in pixels: several blocks.
    const SIDE_PX: u32 = 32;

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

    /// Compresses the test page of `layer` and measures what was lost, over the pixels the test albedo covers.
    fn loss(layer: SpriteLayer) -> Loss {
        let source = page(layer);
        let coverage = coverage(&page(SpriteLayer::Albedo));
        let compressed = compress(&source, layer, &coverage);
        assert_eq!(compressed.format(), LayerEncoding::of(layer).format());
        assert_eq!(
            (compressed.width(), compressed.height()),
            (SIDE_PX, SIDE_PX)
        );
        let mut loss = Loss::default();
        loss.measure(layer, &source, &compressed, &coverage);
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
        let coverage = coverage(&page(SpriteLayer::Albedo));
        for layer in SpriteLayer::ALL {
            let source = page(layer);
            assert_eq!(
                compress(&source, layer, &coverage),
                compress(&source, layer, &coverage),
                "{layer:?}"
            );
        }
    }

    #[test]
    fn coverage_is_read_from_alpha() {
        let albedo = page(SpriteLayer::Albedo);
        let coverage = coverage(&albedo);
        assert!(!coverage[0]);
        assert!(coverage[coverage.len() - 1]);
    }
}
