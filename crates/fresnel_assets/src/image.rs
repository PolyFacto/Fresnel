//! Images, read from PNG files.

use std::error::Error;
use std::fmt;
use std::io::Cursor;

use png::{ColorType, DecodingError, Transformations};

use crate::loader::{Asset, AssetLoader};

/// Bytes of one pixel of an [`Image`]: red, green, blue and alpha.
const RGBA_BYTES: usize = 4;
/// Bytes of one pixel of a grey image with alpha, as the PNG decoder gives it: grey and alpha.
const GREY_ALPHA_BYTES: usize = 2;

/// An image: its pixels, in rows from the top, 8-bit red, green, blue and alpha each.
///
/// The colours are stored as the file gives them, which for a PNG file is sRGB. The alpha is not
/// premultiplied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Asset for Image {}

impl Image {
    /// The width, in pixels.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    /// The height, in pixels.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The pixels, in rows from the top, each pixel 4 bytes: red, green, blue and alpha.
    #[must_use]
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
}

/// Reads [`Image`]s from PNG files, with the `png` extension.
///
/// Every PNG colour type and bit depth is read: palettes, grey and transparency are expanded to
/// red, green, blue and alpha, and 16-bit samples are reduced to 8 bits. An animated PNG gives its
/// default image, the one shown by viewers that do not animate.
///
/// [`Assets::new`](crate::Assets::new) registers it.
#[derive(Clone, Copy, Debug, Default)]
pub struct ImageLoader;

impl AssetLoader for ImageLoader {
    type Asset = Image;
    type Error = ImageError;

    fn extensions(&self) -> &[&str] {
        &["png"]
    }

    fn load(&self, bytes: &[u8]) -> Result<Image, ImageError> {
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_transformations(Transformations::ALPHA | Transformations::STRIP_16);
        let mut reader = decoder.read_info()?;
        let size = reader.output_buffer_size().ok_or(ImageError::TooLarge)?;
        let mut buffer = vec![0; size];
        let frame = reader.next_frame(&mut buffer)?;
        buffer.truncate(frame.buffer_size());
        // With `ALPHA` and `STRIP_16`, the decoder gives 8-bit RGBA, or grey with alpha.
        let pixels = match frame.color_type {
            ColorType::Rgba => buffer,
            ColorType::GrayscaleAlpha => buffer
                .as_chunks::<GREY_ALPHA_BYTES>()
                .0
                .iter()
                .flat_map(|&[grey, alpha]| [grey, grey, grey, alpha])
                .collect(),
            other => return Err(ImageError::UnexpectedColor(other)),
        };
        debug_assert_eq!(
            pixels.len(),
            frame.width as usize * frame.height as usize * RGBA_BYTES
        );
        Ok(Image {
            width: frame.width,
            height: frame.height,
            pixels,
        })
    }
}

/// Why the bytes of a file are not a valid PNG image.
#[derive(Debug)]
#[non_exhaustive]
pub enum ImageError {
    /// The PNG decoder rejected the file.
    Png(DecodingError),
    /// The image does not fit in the memory of the machine.
    TooLarge,
    /// The decoder gave pixels of a colour type it was not asked for.
    UnexpectedColor(ColorType),
}

impl From<DecodingError> for ImageError {
    fn from(error: DecodingError) -> Self {
        Self::Png(error)
    }
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Png(error) => write!(f, "invalid PNG file: {error}"),
            Self::TooLarge => f.write_str("the image does not fit in memory"),
            Self::UnexpectedColor(color) => {
                write!(f, "the PNG decoder gave unexpected {color:?} pixels")
            }
        }
    }
}

impl Error for ImageError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Png(error) => Some(error),
            Self::TooLarge | Self::UnexpectedColor(_) => None,
        }
    }
}
