//! Textures as games describe them: images in memory, which the renderer copies to the GPU.

use fresnel_ecs::Resource;

use crate::error::Error;

/// Most pixels on a side of a texture: the largest 2D texture every GPU of the hardware targets holds (the
/// WebGPU default limit the device asks for, ADR 0011).
pub(crate) const MAX_TEXTURE_SIDE: u32 = 8192;

/// An image sprites are cut from: 8-bit red, green, blue and alpha per pixel, colors sRGB-encoded as image
/// files store them, alpha not premultiplied.
///
/// Built in code for now (loading image files comes with the asset pipeline). The colors of fully transparent
/// pixels still show at the edges of what they surround, where the GPU blends neighbouring pixels: give them
/// the color of the edge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Texture {
    width: u32,
    height: u32,
    /// Row after row, from the top-left corner.
    pixels: Vec<[u8; 4]>,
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
        let sides = 1..=MAX_TEXTURE_SIDE;
        if !sides.contains(&width) || !sides.contains(&height) {
            return Err(Error::TextureSize { width, height });
        }
        let pixels = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| pixel(x, y))
            .collect();
        Ok(Self {
            width,
            height,
            pixels,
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

    /// The pixels, row after row from the top-left corner, as the GPU takes them.
    pub(crate) fn bytes(&self) -> &[u8] {
        self.pixels.as_flattened()
    }
}

/// Names a texture of the [`Textures`] resource, which gave it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TextureId(u32);

impl TextureId {
    /// Where the texture stands among the textures, in the order they were added.
    pub(crate) fn index(self) -> u32 {
        self.0
    }

    /// The texture `index`, as [`index`](Self::index) gives it.
    pub(crate) const fn from_index(index: u32) -> Self {
        Self(index)
    }
}

/// The textures sprites are drawn with, a resource games add to: the renderer copies each one to the GPU
/// before the first frame that follows its addition.
///
/// Textures are kept for the whole run; add to the resource rather than replacing it, which would mix up the
/// [`TextureId`]s the renderer knows.
#[derive(Debug, Default)]
pub struct Textures {
    textures: Vec<Texture>,
}

impl Resource for Textures {}

impl Textures {
    /// No texture.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `texture`; sprites name it by the [`TextureId`] returned.
    ///
    /// # Panics
    ///
    /// Beyond four billion textures.
    pub fn add(&mut self, texture: Texture) -> TextureId {
        let index = u32::try_from(self.textures.len()).expect("fewer than 2^32 textures");
        self.textures.push(texture);
        TextureId(index)
    }

    /// The textures added since the first `count`, in the order they were added.
    pub(crate) fn added_since(&self, count: usize) -> &[Texture] {
        self.textures.get(count..).unwrap_or_default()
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

    #[test]
    fn ids_follow_the_order_of_addition() {
        let mut textures = Textures::new();
        let pixel = || Texture::from_fn(1, 1, |_, _| RED).expect("valid size");
        let first = textures.add(pixel());
        let second = textures.add(pixel());
        assert_eq!((first.index(), second.index()), (0, 1));
        assert_eq!(textures.added_since(1).len(), 1);
        assert!(textures.added_since(2).is_empty());
        assert!(textures.added_since(5).is_empty());
    }
}
