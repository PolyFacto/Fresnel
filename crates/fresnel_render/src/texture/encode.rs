//! Textures written as PNG files: frames captured from the window (`frame_capture.rs`), to compare or keep.

use png::{BitDepth, ColorType, Encoder};

use super::{PixelFormat, Texture};
use crate::error::Error;

impl Texture {
    /// The texture as a PNG file: 8-bit sRGB with alpha, as it decodes from one.
    ///
    /// # Errors
    ///
    /// [`Error::Image`] if its pixels are stored as the GPU reads them (the pages of packed sprites), which PNG
    /// does not hold, or if encoding fails.
    pub fn encode_png(&self) -> Result<Vec<u8>, Error> {
        if self.format != PixelFormat::Rgba8Srgb {
            return Err(Error::Image {
                source: "only textures of 8-bit pixels are written as PNG".into(),
            });
        }
        let mut file = Vec::new();
        let mut encoder = Encoder::new(&mut file, self.width, self.height);
        encoder.set_color(ColorType::Rgba);
        encoder.set_depth(BitDepth::Eight);
        let image_error = |source: png::EncodingError| Error::Image {
            source: source.into(),
        };
        let mut writer = encoder.write_header().map_err(image_error)?;
        writer.write_image_data(&self.data).map_err(image_error)?;
        writer.finish().map_err(image_error)?;
        Ok(file)
    }
}

#[cfg(test)]
mod tests {
    use fresnel_assets::Asset;

    use super::*;

    #[test]
    fn a_texture_comes_back_from_its_png_as_it_was() {
        let texture = Texture::from_fn(3, 2, |x, y| [x as u8 * 80, y as u8 * 90, 7, 200])
            .expect("valid size");
        let file = texture.encode_png().expect("8-bit pixels are written");
        assert_eq!(Texture::decode(&file).expect("a valid PNG"), texture);
    }
}
