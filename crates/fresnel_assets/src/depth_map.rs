//! Depth maps, read from 16-bit grey PNG files.

use std::error::Error;
use std::fmt;
use std::io::Cursor;

use png::{BitDepth, ColorType, DecodingError, Transformations};

use crate::loader::{Asset, AssetLoader};

/// Bytes of one sample of a 16-bit PNG file.
const SAMPLE_BYTES: usize = 2;

/// A depth map: one 16-bit sample per pixel, in rows from the top.
///
/// The samples are kept as the file gives them, at their full precision: the renderer gives them
/// their meaning, a depth added to the pixels of a sprite (see `fresnel_render`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DepthMap {
    width: u32,
    height: u32,
    samples: Vec<u16>,
}

impl Asset for DepthMap {}

impl DepthMap {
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

    /// The samples, in rows from the top, one per pixel.
    #[must_use]
    pub fn samples(&self) -> &[u16] {
        &self.samples
    }
}

/// Reads [`DepthMap`]s from PNG files, with the `png` extension.
///
/// Only 16-bit grey PNG files, without alpha, are read: their samples are kept at their full
/// precision. Any other colour type or bit depth fails, rather than give a depth map of 8 bits
/// or less. An animated PNG gives its default image, the one shown by viewers that do not
/// animate.
///
/// [`Assets::new`](crate::Assets::new) registers it.
#[derive(Clone, Copy, Debug, Default)]
pub struct DepthMapLoader;

impl AssetLoader for DepthMapLoader {
    type Asset = DepthMap;
    type Error = DepthMapError;

    fn extensions(&self) -> &[&str] {
        &["png"]
    }

    fn load(&self, bytes: &[u8]) -> Result<DepthMap, DepthMapError> {
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_transformations(Transformations::IDENTITY);
        let mut reader = decoder.read_info()?;
        let info = reader.info();
        if (info.color_type, info.bit_depth) != (ColorType::Grayscale, BitDepth::Sixteen) {
            return Err(DepthMapError::NotSixteenBitGrey(
                info.color_type,
                info.bit_depth,
            ));
        }
        let size = reader.output_buffer_size().ok_or(DepthMapError::TooLarge)?;
        let mut buffer = vec![0; size];
        let frame = reader.next_frame(&mut buffer)?;
        buffer.truncate(frame.buffer_size());
        // The samples of a PNG file are big-endian.
        let samples: Vec<u16> = buffer
            .as_chunks::<SAMPLE_BYTES>()
            .0
            .iter()
            .map(|&bytes| u16::from_be_bytes(bytes))
            .collect();
        debug_assert_eq!(samples.len(), frame.width as usize * frame.height as usize);
        Ok(DepthMap {
            width: frame.width,
            height: frame.height,
            samples,
        })
    }
}

/// Why the bytes of a file are not a valid depth map.
#[derive(Debug)]
#[non_exhaustive]
pub enum DepthMapError {
    /// The PNG decoder rejected the file.
    Png(DecodingError),
    /// The depth map does not fit in the memory of the machine.
    TooLarge,
    /// The file is not a 16-bit grey PNG file: its colour type and its bit depth.
    NotSixteenBitGrey(ColorType, BitDepth),
}

impl From<DecodingError> for DepthMapError {
    fn from(error: DecodingError) -> Self {
        Self::Png(error)
    }
}

impl fmt::Display for DepthMapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Png(error) => write!(f, "invalid PNG file: {error}"),
            Self::TooLarge => f.write_str("the depth map does not fit in memory"),
            Self::NotSixteenBitGrey(color, depth) => write!(
                f,
                "a depth map is a 16-bit grey PNG file, not a {depth:?} {color:?} one"
            ),
        }
    }
}

impl Error for DepthMapError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Png(error) => Some(error),
            Self::TooLarge | Self::NotSixteenBitGrey(..) => None,
        }
    }
}
