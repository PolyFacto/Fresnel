//! PNG files for the tests, encoded with the `png` crate so that the repository holds no image.

use png::{BitDepth, ColorType};

/// Encodes a PNG image.
pub fn encode_png(
    width: u32,
    height: u32,
    color: ColorType,
    depth: BitDepth,
    configure: impl FnOnce(&mut png::Encoder<'_, &mut Vec<u8>>),
    data: &[u8],
) -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(color);
        encoder.set_depth(depth);
        configure(&mut encoder);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(data).unwrap();
    }
    bytes
}

/// Encodes an 8-bit RGBA PNG image.
pub fn encode_rgba(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    encode_png(
        width,
        height,
        ColorType::Rgba,
        BitDepth::Eight,
        |_| {},
        pixels,
    )
}
