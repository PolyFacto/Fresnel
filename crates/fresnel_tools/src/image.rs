//! Images of sprite layers, in the PNG formats of the rendered sprite's contract (docs/asset-pipeline.md): read
//! from the rendered frames, cut, and written into atlas pages.

use std::fmt::{self, Display};
use std::io::Cursor;

use fresnel_assets::SpriteLayer;
use png::{BitDepth, ColorType, Transformations};

/// Byte that fills the empty pixels of the depth layer: every channel at its maximum, the depth layer's 1,
/// farthest from the camera.
const FARTHEST_DEPTH_BYTE: u8 = u8::MAX;
/// Index of the alpha channel in an albedo pixel, red, green, blue then alpha.
const ALBEDO_ALPHA_CHANNEL: usize = 3;

/// How a layer's pixels are stored: the PNG color type and bit depth the contract sets, and the byte its empty
/// pixels are made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LayerFormat {
    color: ColorType,
    depth: BitDepth,
    empty_byte: u8,
}

impl LayerFormat {
    /// The format of `layer`.
    pub(crate) fn of(layer: SpriteLayer) -> Self {
        let (color, depth) = match layer {
            SpriteLayer::Albedo => (ColorType::Rgba, BitDepth::Eight),
            SpriteLayer::Normal => (ColorType::Rgb, BitDepth::Sixteen),
            SpriteLayer::Depth | SpriteLayer::BackDepth => {
                (ColorType::Grayscale, BitDepth::Sixteen)
            }
            SpriteLayer::Orm | SpriteLayer::Emission => (ColorType::Rgb, BitDepth::Eight),
        };
        let empty_byte = match layer {
            SpriteLayer::Depth | SpriteLayer::BackDepth => FARTHEST_DEPTH_BYTE,
            _ => 0,
        };
        Self {
            color,
            depth,
            empty_byte,
        }
    }

    /// 8-bit RGBA: the albedo layer's, and the frames the light test compares.
    pub(crate) fn rgba8() -> Self {
        Self::of(SpriteLayer::Albedo)
    }

    /// Channels of one pixel.
    pub(crate) fn channels(self) -> usize {
        self.color.samples()
    }

    /// Bytes of one pixel.
    pub(crate) fn bytes_per_pixel(self) -> usize {
        self.channels() * usize::from(self.depth as u8).div_ceil(8)
    }
}

impl Display for LayerFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}, {} bits per channel", self.color, self.depth as u8)
    }
}

/// A rectangle of pixels, from the top left corner of an image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rect {
    /// Its left column.
    pub(crate) x: u32,
    /// Its top row.
    pub(crate) y: u32,
    /// Its width, in pixels.
    pub(crate) width: u32,
    /// Its height, in pixels.
    pub(crate) height: u32,
}

/// An image of one layer: its pixels, row by row from the top, as the PNG file stores them (16-bit channels big
/// endian).
#[derive(Debug, PartialEq)]
pub(crate) struct Image {
    format: LayerFormat,
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Image {
    /// An image of `width` × `height` empty pixels.
    pub(crate) fn empty(format: LayerFormat, width: u32, height: u32) -> Self {
        let length = format.bytes_per_pixel() * width as usize * height as usize;
        Self {
            format,
            width,
            height,
            pixels: vec![format.empty_byte; length],
        }
    }

    /// Reads a PNG file of `format`, as it is: 16-bit channels stay 16 bits.
    ///
    /// # Errors
    ///
    /// What is wrong, if `bytes` are not a PNG image or not of `format`.
    pub(crate) fn decode(bytes: &[u8], format: LayerFormat) -> Result<Self, String> {
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_transformations(Transformations::IDENTITY);
        let mut reader = decoder.read_info().map_err(|error| error.to_string())?;
        let info = reader.info();
        let found = LayerFormat {
            color: info.color_type,
            depth: info.bit_depth,
            ..format
        };
        if found != format {
            return Err(format!("its pixels are {found}, expected {format}"));
        }
        let (width, height) = (info.width, info.height);
        let mut pixels = vec![
            0;
            reader
                .output_buffer_size()
                .ok_or("the image is too large")?
        ];
        let frame = reader
            .next_frame(&mut pixels)
            .map_err(|error| error.to_string())?;
        pixels.truncate(frame.buffer_size());
        Ok(Self {
            format,
            width,
            height,
            pixels,
        })
    }

    /// The PNG file of the image, the same bytes for the same pixels: no metadata (date, software) is written.
    /// Tests render frames with it; the light test writes its comparisons.
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, self.width, self.height);
        encoder.set_color(self.format.color);
        encoder.set_depth(self.format.depth);
        encoder.set_compression(png::Compression::High);
        let mut writer = encoder
            .write_header()
            .expect("a PNG header of a valid format is written into memory");
        writer
            .write_image_data(&self.pixels)
            .expect("the pixels match the image's size and format, and are written into memory");
        writer
            .finish()
            .expect("a PNG image is finished into memory");
        bytes
    }

    /// An image of `format` of `width` × `height` pixels holding `values`: every channel of every pixel, row
    /// after row from the top left corner, from 0 to 1, as [`Self::values`] gives them. Values are rounded to the
    /// nearest the format holds.
    ///
    /// # Panics
    ///
    /// If there are not as many values as the image has channels.
    pub(crate) fn from_values(
        format: LayerFormat,
        width: u32,
        height: u32,
        values: &[f32],
    ) -> Self {
        let mut image = Self::empty(format, width, height);
        assert_eq!(
            values.len(),
            format.channels() * width as usize * height as usize,
            "one value per channel of every pixel"
        );
        image.pixels = match format.depth {
            BitDepth::Sixteen => values
                .iter()
                .flat_map(|&value| (quantize(value, f32::from(u16::MAX)) as u16).to_be_bytes())
                .collect(),
            _ => values
                .iter()
                .map(|&value| quantize(value, f32::from(u8::MAX)) as u8)
                .collect(),
        };
        image
    }

    /// Its format.
    pub(crate) fn format(&self) -> LayerFormat {
        self.format
    }

    /// Width and height, in pixels.
    pub(crate) fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Bytes of its pixels.
    pub(crate) fn byte_count(&self) -> usize {
        self.pixels.len()
    }

    /// Channels of a pixel.
    pub(crate) fn channels(&self) -> usize {
        self.format.channels()
    }

    /// The value of every channel of every pixel, row after row from the top left corner, from 0 to 1.
    pub(crate) fn values(&self) -> Vec<f32> {
        match self.format.depth {
            BitDepth::Sixteen => self
                .pixels
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&bytes| f32::from(u16::from_be_bytes(bytes)) / f32::from(u16::MAX))
                .collect(),
            _ => self
                .pixels
                .iter()
                .map(|&byte| f32::from(byte) / f32::from(u8::MAX))
                .collect(),
        }
    }

    /// The alpha of every pixel, row after row from the top left corner: this must be an albedo image, whose alpha
    /// is the coverage.
    ///
    /// # Panics
    ///
    /// If the image is not of the albedo layer's format.
    pub(crate) fn alpha(&self) -> Vec<u8> {
        assert_eq!(self.format, LayerFormat::of(SpriteLayer::Albedo));
        self.pixels
            .chunks_exact(self.format.bytes_per_pixel())
            .map(|pixel| pixel[ALBEDO_ALPHA_CHANNEL])
            .collect()
    }

    /// The pixels of `region`, as an image of their own.
    ///
    /// # Panics
    ///
    /// If the region does not fit in the image.
    pub(crate) fn crop(&self, region: Rect) -> Self {
        let mut cropped = Self::empty(self.format, region.width, region.height);
        cropped.copy(self, region, 0, 0);
        cropped
    }

    /// Copies the pixels of `source` in `region` to this image, with the region's top left corner at `(x, y)`.
    ///
    /// # Panics
    ///
    /// If the images are not of the same format, or if the region does not fit in `source` or at `(x, y)` in this
    /// image.
    pub(crate) fn copy(&mut self, source: &Self, region: Rect, x: u32, y: u32) {
        assert_eq!(self.format, source.format, "images of different formats");
        assert!(
            region.x + region.width <= source.width && region.y + region.height <= source.height
        );
        assert!(x + region.width <= self.width && y + region.height <= self.height);
        let row_bytes = self.format.bytes_per_pixel() * region.width as usize;
        for row in 0..region.height {
            let from = source.offset(region.x, region.y + row);
            let to = self.offset(x, y + row);
            self.pixels[to..to + row_bytes].copy_from_slice(&source.pixels[from..from + row_bytes]);
        }
    }

    /// Where the pixel at `(x, y)` starts in [`Self::pixels`].
    fn offset(&self, x: u32, y: u32) -> usize {
        (y as usize * self.width as usize + x as usize) * self.format.bytes_per_pixel()
    }

    /// An image of `width` × `height` pixels, each one `pixel(x, y)`.
    #[cfg(test)]
    pub(crate) fn from_fn(
        format: LayerFormat,
        width: u32,
        height: u32,
        pixel: impl Fn(u32, u32) -> Vec<u8>,
    ) -> Self {
        let mut image = Self::empty(format, width, height);
        for y in 0..height {
            for x in 0..width {
                let offset = image.offset(x, y);
                let bytes = pixel(x, y);
                image.pixels[offset..offset + bytes.len()].copy_from_slice(&bytes);
            }
        }
        image
    }

    /// The smallest rectangle holding every pixel the model covers, if it covers any: this must be an albedo
    /// image, whose alpha is the coverage.
    ///
    /// # Panics
    ///
    /// If the image is not of the albedo layer's format.
    pub(crate) fn coverage_bounds(&self) -> Option<Rect> {
        assert_eq!(self.format, LayerFormat::of(SpriteLayer::Albedo));
        let bytes_per_pixel = self.format.bytes_per_pixel();
        let row_bytes = bytes_per_pixel * self.width as usize;
        let mut bounds: Option<(u32, u32, u32, u32)> = None;
        for (y, row) in (0..).zip(self.pixels.chunks_exact(row_bytes)) {
            let covered = row
                .chunks_exact(bytes_per_pixel)
                .map(|pixel| pixel[ALBEDO_ALPHA_CHANNEL] != 0);
            let mut columns = (0..)
                .zip(covered)
                .filter_map(|(x, is_covered)| is_covered.then_some(x));
            let Some(first) = columns.next() else {
                continue;
            };
            let last = columns.last().unwrap_or(first);
            bounds = Some(match bounds {
                None => (first, y, last, y),
                Some((left, top, right, _)) => (left.min(first), top, right.max(last), y),
            });
        }
        bounds.map(|(left, top, right, bottom)| Rect {
            x: left,
            y: top,
            width: right - left + 1,
            height: bottom - top + 1,
        })
    }
}

/// The whole number nearest to `value` × `max`, `value` from 0 to 1 (clamped beyond): a channel's stored value.
fn quantize(value: f32, max: f32) -> f32 {
    (value.clamp(0.0, 1.0) * max).round()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An albedo image of `width` × `height` pixels, covered where `is_covered(x, y)`.
    fn albedo(width: u32, height: u32, is_covered: impl Fn(u32, u32) -> bool) -> Image {
        Image::from_fn(
            LayerFormat::of(SpriteLayer::Albedo),
            width,
            height,
            |x, y| {
                if is_covered(x, y) {
                    vec![x as u8, y as u8, 7, u8::MAX]
                } else {
                    vec![0; 4]
                }
            },
        )
    }

    #[test]
    fn every_layer_has_the_format_of_the_contract() {
        let bytes: Vec<_> = SpriteLayer::ALL
            .map(|layer| LayerFormat::of(layer).bytes_per_pixel())
            .to_vec();
        assert_eq!(bytes, [4, 6, 2, 2, 3, 3]);
    }

    #[test]
    fn empty_pixels_are_transparent_and_farthest() {
        let albedo = Image::empty(LayerFormat::of(SpriteLayer::Albedo), 2, 1);
        assert_eq!(albedo.pixels, [0; 8]);
        let depth = Image::empty(LayerFormat::of(SpriteLayer::Depth), 2, 1);
        assert_eq!(depth.pixels, [u8::MAX; 4]);
    }

    #[test]
    fn every_layer_reads_back_as_written() {
        for layer in SpriteLayer::ALL {
            let format = LayerFormat::of(layer);
            let mut image = Image::empty(format, 3, 2);
            for (byte, value) in image.pixels.iter_mut().zip(0..) {
                *byte = value;
            }
            let read = Image::decode(&image.encode(), format).expect("the image is valid");
            assert_eq!(read, image, "{layer:?}");
        }
    }

    #[test]
    fn values_span_zero_to_one_at_every_bit_depth() {
        let mut depth = Image::empty(LayerFormat::of(SpriteLayer::Depth), 2, 1);
        depth.pixels = vec![0, 0, 0x80, 0x00];
        assert_eq!(depth.values(), [0.0, 32768.0 / 65535.0]);
        assert_eq!(depth.channels(), 1);
        let albedo = albedo(1, 1, |_, _| true);
        assert_eq!(albedo.values(), [0.0, 0.0, 7.0 / 255.0, 1.0]);
        assert_eq!(albedo.channels(), 4);
    }

    #[test]
    fn values_come_back_as_they_were_stored() {
        for layer in SpriteLayer::ALL {
            let format = LayerFormat::of(layer);
            let mut image = Image::empty(format, 3, 2);
            for (byte, value) in image.pixels.iter_mut().zip(0_u8..) {
                *byte = value.wrapping_mul(37);
            }
            let (width, height) = image.size();
            let values = image.values();
            assert_eq!(
                Image::from_values(format, width, height, &values),
                image,
                "{layer:?}"
            );
        }
        let depth = Image::from_values(LayerFormat::of(SpriteLayer::Depth), 2, 1, &[-0.5, 2.0]);
        assert_eq!(depth.pixels, [0, 0, u8::MAX, u8::MAX]);
    }

    #[test]
    fn a_crop_keeps_the_regions_pixels_and_their_alpha() {
        let image = albedo(4, 3, |x, y| x == 2 && y == 1);
        let crop = image.crop(Rect {
            x: 1,
            y: 1,
            width: 3,
            height: 2,
        });
        assert_eq!(crop.size(), (3, 2));
        assert_eq!(crop.alpha(), [0, u8::MAX, 0, 0, 0, 0]);
        assert_eq!(
            crop.values()[4..8],
            image.values()[(4 + 2) * 4..(4 + 2) * 4 + 4]
        );
    }

    #[test]
    fn the_same_pixels_give_the_same_bytes() {
        let image = albedo(16, 16, |x, y| x > y);
        assert_eq!(image.encode(), image.encode());
    }

    #[test]
    fn an_image_of_another_format_is_refused() {
        let normal = Image::empty(LayerFormat::of(SpriteLayer::Orm), 2, 2).encode();
        let problem = Image::decode(&normal, LayerFormat::of(SpriteLayer::Normal))
            .expect_err("the image has 8 bits per channel, where normals have 16");
        assert_eq!(
            problem,
            "its pixels are Rgb, 8 bits per channel, expected Rgb, 16 bits per channel"
        );
    }

    #[test]
    fn bytes_that_are_not_png_are_refused() {
        assert!(Image::decode(b"not a png", LayerFormat::of(SpriteLayer::Albedo)).is_err());
    }

    #[test]
    fn coverage_bounds_hold_every_covered_pixel() {
        let image = albedo(10, 8, |x, y| {
            (x == 2 && y == 5) || (x == 6 && y == 1) || (x == 4 && y == 3)
        });
        assert_eq!(
            image.coverage_bounds(),
            Some(Rect {
                x: 2,
                y: 1,
                width: 5,
                height: 5,
            })
        );
    }

    #[test]
    fn a_fully_covered_image_keeps_its_bounds() {
        let image = albedo(3, 2, |_, _| true);
        assert_eq!(
            image.coverage_bounds(),
            Some(Rect {
                x: 0,
                y: 0,
                width: 3,
                height: 2,
            })
        );
    }

    #[test]
    fn an_empty_image_covers_nothing() {
        assert_eq!(albedo(4, 4, |_, _| false).coverage_bounds(), None);
    }

    #[test]
    fn a_region_is_copied_where_asked() {
        let source = albedo(4, 4, |_, _| true);
        let mut page = Image::empty(source.format, 5, 3);
        let region = Rect {
            x: 1,
            y: 2,
            width: 2,
            height: 2,
        };
        page.copy(&source, region, 3, 1);
        assert_eq!(
            page.coverage_bounds(),
            Some(Rect {
                x: 3,
                y: 1,
                ..region
            })
        );
        let corner = page.offset(3, 1);
        assert_eq!(page.pixels[corner..corner + 4], [1, 2, 7, u8::MAX]);
    }
}
