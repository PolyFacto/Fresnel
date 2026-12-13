//! Textures as games describe them: images in memory, which the renderer copies to the GPU.

mod decode;
mod encode;

use fresnel_assets::GpuImageFormat;

use crate::error::Error;

/// Most pixels on a side of a texture: the largest 2D texture every GPU of the hardware targets holds (the
/// WebGPU default limit the device asks for, ADR 0011).
pub(crate) const MAX_TEXTURE_SIDE: u32 = 8192;

/// An image sprites are cut from: red, green, blue and alpha per pixel, colors sRGB-encoded as image files store
/// them, alpha not premultiplied.
///
/// Textures are assets: games load them into the [`Assets<Texture>`](fresnel_assets::Assets) resource, from PNG
/// files or from the block-compressed `.ftex` pages of packed sprites ([`GpuImage`](fresnel_assets::GpuImage)),
/// and sprites name them by their [`Handle`](fresnel_assets::Handle). Textures made in code are
/// [`add`](fresnel_assets::Assets::add)ed to it. The colors of fully transparent pixels still show at the edges of
/// what they surround, where the GPU blends neighbouring pixels: give them the color of the edge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Texture {
    width: u32,
    height: u32,
    format: PixelFormat,
    /// Levels: the full size, then its mipmaps, each half the previous one's width and height.
    levels: u32,
    /// As the GPU takes them: level after level, each row after row from the top-left corner, of pixels or of
    /// blocks.
    data: Vec<u8>,
}

/// How a [`Texture`]'s pixels are stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PixelFormat {
    /// 8-bit red, green, blue and alpha, colors sRGB-encoded: images decoded from PNG, and made in code.
    Rgba8Srgb,
    /// As a `.ftex` file stores them, which the GPU reads as they are.
    Gpu(GpuImageFormat),
}

impl Texture {
    /// A texture of `width`×`height` pixels, each given by `pixel(x, y)`, from the top-left corner (0, 0).
    ///
    /// # Errors
    ///
    /// [`Error::TextureSize`] if a side has no pixel or more than the GPUs of the hardware targets hold
    /// (8192).
    ///
    /// ```
    /// use fresnel_render::Texture;
    ///
    /// // A 16×16 checkerboard, opaque.
    /// let checkers = Texture::from_fn(16, 16, |x, y| {
    ///     if (x + y) % 2 == 0 { [255, 255, 255, 255] } else { [40, 40, 40, 255] }
    /// })?;
    /// assert_eq!(checkers.width(), 16);
    /// # Ok::<(), fresnel_render::Error>(())
    /// ```
    pub fn from_fn(
        width: u32,
        height: u32,
        mut pixel: impl FnMut(u32, u32) -> [u8; 4],
    ) -> Result<Self, Error> {
        check_size(width, height)?;
        let data = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .flat_map(|(x, y)| pixel(x, y))
            .collect();
        Ok(Self {
            width,
            height,
            format: PixelFormat::Rgba8Srgb,
            levels: 1,
            data,
        })
    }

    /// Width, in pixels.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height, in pixels.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    /// How its pixels are stored.
    pub(crate) fn format(&self) -> PixelFormat {
        self.format
    }

    /// Levels: 1 for the full size alone, more with mipmaps (the pages of packed sprites).
    pub(crate) fn levels(&self) -> u32 {
        self.levels
    }

    /// The pixels of every level, each row after row from the top-left corner, as the GPU takes them.
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.data
    }
}

/// Checks that a texture of `width`×`height` pixels can be drawn.
///
/// # Errors
///
/// [`Error::TextureSize`] if a side has no pixel or more than the GPUs of the hardware targets hold (8192).
fn check_size(width: u32, height: u32) -> Result<(), Error> {
    let sides = 1..=MAX_TEXTURE_SIDE;
    if sides.contains(&width) && sides.contains(&height) {
        Ok(())
    } else {
        Err(Error::TextureSize { width, height })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [255, 0, 0, 255];

    #[test]
    fn pixels_go_row_after_row_from_the_top_left() {
        let texture =
            Texture::from_fn(3, 2, |x, y| [x as u8, y as u8, 0, 255]).expect("valid size");
        assert_eq!(
            texture.bytes(),
            [
                0, 0, 0, 255, 1, 0, 0, 255, 2, 0, 0, 255, //
                0, 1, 0, 255, 1, 1, 0, 255, 2, 1, 0, 255,
            ]
        );
    }

    #[test]
    fn sides_are_one_to_the_largest_pixels() {
        assert!(Texture::from_fn(1, MAX_TEXTURE_SIDE, |_, _| RED).is_ok());
        for (width, height) in [(0, 4), (4, 0), (MAX_TEXTURE_SIDE + 1, 1)] {
            assert!(matches!(
                Texture::from_fn(width, height, |_, _| RED),
                Err(Error::TextureSize { .. })
            ));
        }
    }
}
