//! Textures loaded from PNG files (ADR 0032), or from `.ftex` files stored as the GPU reads them (ADR 0041).

use std::io::Cursor;

use fresnel_assets::{Asset, GpuImage};
use png::{ColorType, DecodingError, Transformations};

use super::{PixelFormat, Texture, check_size};
use crate::error::Error;

/// Every PNG becomes 8 bits per channel with an alpha channel: palettes and bit depths under 8 are expanded,
/// 16-bit channels keep their high byte, and an opaque alpha is added where the image has none. Only grey
/// with alpha and RGBA come out.
const TRANSFORMATIONS: Transformations = Transformations::EXPAND
    .union(Transformations::STRIP_16)
    .union(Transformations::ALPHA);
/// Bytes of a grey and alpha pixel.
const GREY_ALPHA_BYTES: usize = 2;

/// A texture is loaded from a PNG file, of any color type and bit depth, its colors read as sRGB: the color
/// space of image files, and of Blender's color exports. 16-bit channels are rounded down to 8 bits.
///
/// Or from a `.ftex` file ([`GpuImage`]), such as the pages of packed sprites: its pixels and its mipmaps go to
/// the GPU as they are, block-compressed.
impl Asset for Texture {
    type Error = Error;

    fn decode(bytes: &[u8]) -> Result<Self, Error> {
        if GpuImage::is_gpu_image(bytes) {
            decode_gpu_image(bytes)
        } else {
            decode_png(bytes)
        }
    }
}

/// A texture of the pixels of a `.ftex` file, as they are.
fn decode_gpu_image(bytes: &[u8]) -> Result<Texture, Error> {
    let image = GpuImage::decode(bytes).map_err(image_error)?;
    check_size(image.width(), image.height())?;
    Ok(Texture {
        width: image.width(),
        height: image.height(),
        format: PixelFormat::Gpu(image.format()),
        levels: image.levels(),
        data: image.data().to_vec(),
    })
}

/// A texture of the pixels of a PNG file, 8-bit sRGB with alpha.
fn decode_png(bytes: &[u8]) -> Result<Texture, Error> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(TRANSFORMATIONS);
    // The size is checked before the pixels are decoded, so that no file makes the decoder allocate more than
    // a texture can hold.
    let header = decoder.read_header_info().map_err(image_error)?;
    let (width, height) = (header.width, header.height);
    check_size(width, height)?;
    let mut reader = decoder.read_info().map_err(image_error)?;
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| image_error(DecodingError::LimitsExceeded))?;
    let mut buffer = vec![0; size];
    let frame = reader.next_frame(&mut buffer).map_err(image_error)?;
    let bytes = &buffer[..frame.buffer_size()];
    let data = match frame.color_type {
        ColorType::Rgba => bytes.to_vec(),
        ColorType::GrayscaleAlpha => bytes
            .as_chunks::<GREY_ALPHA_BYTES>()
            .0
            .iter()
            .flat_map(|&[grey, alpha]| [grey, grey, grey, alpha])
            .collect(),
        other => {
            return Err(image_error(format!(
                "decoded as {other:?} pixels, where RGBA or grey with alpha was asked for"
            )));
        }
    };
    Ok(Texture {
        width,
        height,
        format: PixelFormat::Rgba8Srgb,
        levels: 1,
        data,
    })
}

/// An image that could not be decoded, because of `source`.
fn image_error(source: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> Error {
    Error::Image {
        source: source.into(),
    }
}

#[cfg(test)]
mod tests {
    use fresnel_assets::GpuImageFormat;
    use png::{BitDepth, Encoder};

    use super::*;
    use crate::texture::MAX_TEXTURE_SIDE;

    /// A PNG of `width`×`height` pixels of `color` and `depth`, whose samples are `data`, with `palette` and
    /// transparency (`tRNS`) chunks when given.
    struct Png<'a> {
        width: u32,
        height: u32,
        color: ColorType,
        depth: BitDepth,
        data: &'a [u8],
        palette: Option<&'a [u8]>,
        transparency: Option<&'a [u8]>,
    }

    impl<'a> Png<'a> {
        /// One row of `width` pixels of `color`, 8 bits per channel.
        fn row(width: u32, color: ColorType, data: &'a [u8]) -> Self {
            Self {
                width,
                height: 1,
                color,
                depth: BitDepth::Eight,
                data,
                palette: None,
                transparency: None,
            }
        }

        fn encode(&self) -> Vec<u8> {
            let mut bytes = Vec::new();
            let mut encoder = Encoder::new(&mut bytes, self.width, self.height);
            encoder.set_color(self.color);
            encoder.set_depth(self.depth);
            if let Some(palette) = self.palette {
                encoder.set_palette(palette);
            }
            if let Some(transparency) = self.transparency {
                encoder.set_trns(transparency);
            }
            let mut writer = encoder.write_header().expect("test images are valid");
            writer
                .write_image_data(self.data)
                .expect("test images are valid");
            writer.finish().expect("test images are valid");
            bytes
        }

        fn decode(&self) -> Result<Texture, Error> {
            Texture::decode(&self.encode())
        }

        /// The pixels of the decoded texture.
        fn pixels(&self) -> Vec<[u8; 4]> {
            let texture = self.decode().expect("test images decode");
            texture.data.as_chunks::<4>().0.to_vec()
        }
    }

    #[test]
    fn rgba_pixels_are_kept_as_they_are() {
        let data = [255, 0, 0, 255, 10, 20, 30, 0];
        let texture = Png::row(2, ColorType::Rgba, &data)
            .decode()
            .expect("valid image");
        assert_eq!((texture.width(), texture.height()), (2, 1));
        assert_eq!(texture.bytes(), data);
    }

    #[test]
    fn images_without_alpha_become_opaque() {
        let rgb = Png::row(1, ColorType::Rgb, &[1, 2, 3]);
        assert_eq!(rgb.pixels(), [[1, 2, 3, 255]]);
        let grey = Png::row(2, ColorType::Grayscale, &[7, 200]);
        assert_eq!(grey.pixels(), [[7, 7, 7, 255], [200, 200, 200, 255]]);
    }

    #[test]
    fn grey_with_alpha_spreads_to_every_color_channel() {
        let grey_alpha = Png::row(1, ColorType::GrayscaleAlpha, &[90, 128]);
        assert_eq!(grey_alpha.pixels(), [[90, 90, 90, 128]]);
    }

    #[test]
    fn palettes_are_expanded_with_their_transparency() {
        let indexed = Png {
            palette: Some(&[255, 0, 0, 0, 0, 255]),
            transparency: Some(&[255, 0]),
            ..Png::row(2, ColorType::Indexed, &[0, 1])
        };
        assert_eq!(indexed.pixels(), [[255, 0, 0, 255], [0, 0, 255, 0]]);
    }

    #[test]
    fn sixteen_bit_channels_keep_their_high_byte() {
        let deep = Png {
            depth: BitDepth::Sixteen,
            ..Png::row(
                1,
                ColorType::Rgba,
                &[0x12, 0x34, 0xAB, 0xCD, 0, 0xFF, 0xFF, 0xFF],
            )
        };
        assert_eq!(deep.pixels(), [[0x12, 0xAB, 0, 0xFF]]);
    }

    #[test]
    fn images_larger_than_a_texture_are_refused() {
        let width = MAX_TEXTURE_SIDE + 1;
        let data = vec![0; width as usize];
        let wide = Png::row(width, ColorType::Grayscale, &data);
        assert!(matches!(wide.decode(), Err(Error::TextureSize { .. })));
    }

    #[test]
    fn bytes_that_are_no_png_are_refused() {
        assert!(matches!(
            Texture::decode(b"not a png"),
            Err(Error::Image { .. })
        ));
        let mut truncated = Png::row(1, ColorType::Rgb, &[1, 2, 3]).encode();
        truncated.truncate(truncated.len() / 2);
        assert!(matches!(
            Texture::decode(&truncated),
            Err(Error::Image { .. })
        ));
    }

    /// The `.ftex` file of an image of `width` × `height` pixels of `format` and its `levels` levels, its bytes
    /// counting up.
    fn gpu_image(format: GpuImageFormat, width: u32, height: u32, levels: u32) -> Vec<u8> {
        let bytes = (0..levels)
            .map(|level| format.data_bytes(width >> level, height >> level))
            .sum();
        let data = (0..bytes).map(|byte| byte as u8).collect();
        GpuImage::new(format, width, height, levels, data)
            .expect("the data fits")
            .encode()
    }

    #[test]
    fn gpu_images_keep_their_format_levels_and_bytes() {
        let bytes = gpu_image(GpuImageFormat::Bc7Srgb, 16, 8, 2);
        let texture = Texture::decode(&bytes).expect("a valid image");
        assert_eq!((texture.width(), texture.height()), (16, 8));
        assert_eq!(texture.levels(), 2);
        assert_eq!(texture.format(), PixelFormat::Gpu(GpuImageFormat::Bc7Srgb));
        assert_eq!(
            texture.bytes(),
            GpuImage::decode(&bytes).expect("valid").data()
        );
    }

    #[test]
    fn gpu_images_larger_than_a_texture_or_invalid_are_refused() {
        let wide = gpu_image(GpuImageFormat::Bc4, MAX_TEXTURE_SIDE + 4, 4, 1);
        assert!(matches!(
            Texture::decode(&wide),
            Err(Error::TextureSize { .. })
        ));
        let mut truncated = gpu_image(GpuImageFormat::Bc4, 4, 4, 1);
        truncated.pop();
        assert!(matches!(
            Texture::decode(&truncated),
            Err(Error::Image { .. })
        ));
    }
}
