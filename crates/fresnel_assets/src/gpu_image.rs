//! Images stored as the GPU reads them, in the engine's own file format (`.ftex`, ADR 0041): the pages of packed
//! sprites, mostly block-compressed, written by `fresnel_tools pack` and copied to the GPU as they are.

use std::fmt;

/// The first bytes of every `.ftex` file.
const MAGIC: [u8; 4] = *b"FTEX";
/// The version of the format this build writes and reads.
const VERSION: u16 = 1;
/// Bytes of the header: magic, version, format, width, height.
const HEADER_BYTES: usize = 16;
/// Where the header's fields start, in bytes: the version and format are 16-bit, the sides 32-bit.
const VERSION_AT: usize = 4;
const FORMAT_AT: usize = 6;
const WIDTH_AT: usize = 8;
const HEIGHT_AT: usize = 12;
/// Side of the square blocks block-compressed formats encode together, in pixels: the sides of every
/// [`GpuImage`] are multiples of it.
pub const BLOCK_SIDE_PX: u32 = 4;

/// How the pixels of a [`GpuImage`] are stored: each one a format every GPU of the hardware targets samples
/// (ADR 0011), the GPU decoding blocks as it reads them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GpuImageFormat {
    /// BC7, red, green, blue and alpha in 16-byte blocks of 4 × 4 pixels, colors sRGB-encoded: 1 byte per pixel.
    Bc7Srgb,
    /// BC7, linear values: 1 byte per pixel.
    Bc7,
    /// BC4, one channel (red) in 8-byte blocks: half a byte per pixel.
    Bc4,
    /// Two 8-bit channels (red, green), uncompressed: 2 bytes per pixel, row after row.
    Rg8,
}

impl GpuImageFormat {
    /// Every format, in the order of their codes in the file.
    const ALL: [Self; 4] = [Self::Bc7Srgb, Self::Bc7, Self::Bc4, Self::Rg8];

    /// How it stores pixels.
    #[must_use]
    pub fn storage(self) -> Storage {
        match self {
            Self::Bc7Srgb | Self::Bc7 => Storage::Blocks { bytes: 16 },
            Self::Bc4 => Storage::Blocks { bytes: 8 },
            Self::Rg8 => Storage::Pixels { bytes: 2 },
        }
    }

    /// Bytes of an image of `width` × `height` pixels, sides multiples of [`BLOCK_SIDE_PX`].
    #[must_use]
    pub fn data_bytes(self, width: u32, height: u32) -> usize {
        let pixels = width as usize * height as usize;
        match self.storage() {
            Storage::Blocks { bytes } => pixels / (BLOCK_SIDE_PX * BLOCK_SIDE_PX) as usize * bytes,
            Storage::Pixels { bytes } => pixels * bytes,
        }
    }

    /// What messages call it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Bc7Srgb => "BC7 sRGB",
            Self::Bc7 => "BC7",
            Self::Bc4 => "BC4",
            Self::Rg8 => "RG 8 bits",
        }
    }

    /// Its code in the file.
    fn code(self) -> u16 {
        Self::ALL
            .iter()
            .position(|&format| format == self)
            .expect("every format is listed") as u16
    }
}

/// How a [`GpuImageFormat`] stores pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    /// Compressed, by blocks of [`BLOCK_SIDE_PX`] × [`BLOCK_SIDE_PX`] pixels, row of blocks after row of blocks.
    Blocks {
        /// Bytes of a block.
        bytes: usize,
    },
    /// Uncompressed, pixel by pixel, row after row.
    Pixels {
        /// Bytes of a pixel.
        bytes: usize,
    },
}

/// An image stored as the GPU reads it: its pixels in a [`GpuImageFormat`], from the top left corner, row of
/// blocks after row of blocks (or row of pixels after row of pixels, uncompressed). Its sides are multiples of
/// [`BLOCK_SIDE_PX`].
///
/// Saved as a `.ftex` file: a 16-byte header (`FTEX`, the format's version, the pixel format, the width and the
/// height, little endian) followed by the blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuImage {
    format: GpuImageFormat,
    width: u32,
    height: u32,
    data: Vec<u8>,
}

impl GpuImage {
    /// An image of `width` × `height` pixels of `format`, made of `data`.
    ///
    /// # Errors
    ///
    /// [`GpuImageProblem::Size`] if a side is 0 or not a multiple of [`BLOCK_SIDE_PX`],
    /// [`GpuImageProblem::DataLength`] if `data` does not hold the image's pixels exactly.
    pub fn new(
        format: GpuImageFormat,
        width: u32,
        height: u32,
        data: Vec<u8>,
    ) -> Result<Self, GpuImageProblem> {
        let is_whole_blocks = |side: u32| side > 0 && side.is_multiple_of(BLOCK_SIDE_PX);
        if !(is_whole_blocks(width) && is_whole_blocks(height)) {
            return Err(GpuImageProblem::Size { width, height });
        }
        let expected = format.data_bytes(width, height);
        if data.len() != expected {
            return Err(GpuImageProblem::DataLength {
                found: data.len(),
                expected,
            });
        }
        Ok(Self {
            format,
            width,
            height,
            data,
        })
    }

    /// Whether `bytes` start as a `.ftex` file does, whatever follows.
    #[must_use]
    pub fn is_gpu_image(bytes: &[u8]) -> bool {
        bytes.starts_with(&MAGIC)
    }

    /// Reads a `.ftex` file.
    ///
    /// # Errors
    ///
    /// A [`GpuImageProblem`] naming what is wrong: not a `.ftex` file, a version or format this build does not
    /// read, or a size and data that do not match.
    pub fn decode(bytes: &[u8]) -> Result<Self, GpuImageProblem> {
        let Some((header, data)) = bytes.split_first_chunk::<HEADER_BYTES>() else {
            return Err(GpuImageProblem::NotGpuImage);
        };
        if !Self::is_gpu_image(header) {
            return Err(GpuImageProblem::NotGpuImage);
        }
        let u16_at = |at: usize| u16::from_le_bytes([header[at], header[at + 1]]);
        let u32_at = |at: usize| {
            u32::from_le_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]])
        };
        let version = u16_at(VERSION_AT);
        if version != VERSION {
            return Err(GpuImageProblem::Version { found: version });
        }
        let code = u16_at(FORMAT_AT);
        let format = *GpuImageFormat::ALL
            .get(usize::from(code))
            .ok_or(GpuImageProblem::UnknownFormat { code })?;
        Self::new(format, u32_at(WIDTH_AT), u32_at(HEIGHT_AT), data.to_vec())
    }

    /// The `.ftex` file of the image.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(HEADER_BYTES + self.data.len());
        bytes.extend_from_slice(&MAGIC);
        bytes.extend_from_slice(&VERSION.to_le_bytes());
        bytes.extend_from_slice(&self.format.code().to_le_bytes());
        bytes.extend_from_slice(&self.width.to_le_bytes());
        bytes.extend_from_slice(&self.height.to_le_bytes());
        bytes.extend_from_slice(&self.data);
        bytes
    }

    /// How its pixels are stored.
    #[must_use]
    pub fn format(&self) -> GpuImageFormat {
        self.format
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

    /// The pixels, as the GPU reads them: row of blocks after row of blocks from the top left corner, or row of
    /// pixels after row of pixels.
    #[must_use]
    pub fn data(&self) -> &[u8] {
        &self.data
    }
}

/// Why bytes are not a valid [`GpuImage`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum GpuImageProblem {
    /// The bytes do not start as a `.ftex` file.
    NotGpuImage,
    /// The file is of a version this build does not read.
    Version {
        /// The file's version.
        found: u16,
    },
    /// The file names a pixel format this build does not know.
    UnknownFormat {
        /// The format's code.
        code: u16,
    },
    /// A side is 0 or not a multiple of the block side.
    Size {
        /// Width, in pixels.
        width: u32,
        /// Height, in pixels.
        height: u32,
    },
    /// The data does not hold the image's pixels exactly.
    DataLength {
        /// Bytes found.
        found: usize,
        /// Bytes the image's pixels take.
        expected: usize,
    },
}

impl fmt::Display for GpuImageProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotGpuImage => write!(f, "not a `.ftex` image"),
            Self::Version { found } => write!(
                f,
                "a `.ftex` image of version {found}, where this build reads version {VERSION}: pack it again"
            ),
            Self::UnknownFormat { code } => write!(f, "unknown pixel format {code}"),
            Self::Size { width, height } => write!(
                f,
                "{width}×{height} px: each side must be a multiple of {BLOCK_SIDE_PX}, above 0"
            ),
            Self::DataLength { found, expected } => write!(
                f,
                "{found} bytes of pixels, where the image's pixels take {expected}"
            ),
        }
    }
}

impl std::error::Error for GpuImageProblem {}

#[cfg(test)]
mod tests {
    use super::*;

    /// An 8 × 4 image of `format`, whose bytes count up.
    fn image(format: GpuImageFormat) -> GpuImage {
        let data = (0..format.data_bytes(8, 4))
            .map(|byte| byte as u8)
            .collect();
        GpuImage::new(format, 8, 4, data).expect("the data fits")
    }

    #[test]
    fn every_format_reads_back_as_written() {
        for format in GpuImageFormat::ALL {
            let image = image(format);
            let bytes = image.encode();
            assert!(GpuImage::is_gpu_image(&bytes));
            assert_eq!(GpuImage::decode(&bytes), Ok(image), "{format:?}");
        }
    }

    #[test]
    fn data_takes_a_block_size_per_block_or_a_pixel_size_per_pixel() {
        assert_eq!(GpuImageFormat::Bc7Srgb.data_bytes(8, 4), 32);
        assert_eq!(GpuImageFormat::Bc4.data_bytes(8, 4), 16);
        assert_eq!(GpuImageFormat::Rg8.data_bytes(8, 4), 64);
    }

    #[test]
    fn sides_are_whole_blocks() {
        for (width, height) in [(0, 4), (4, 0), (6, 4), (4, 10)] {
            assert_eq!(
                GpuImage::new(GpuImageFormat::Bc4, width, height, Vec::new()),
                Err(GpuImageProblem::Size { width, height })
            );
        }
    }

    #[test]
    fn data_of_another_length_is_refused() {
        assert_eq!(
            GpuImage::new(GpuImageFormat::Bc7, 4, 4, vec![0; 8]),
            Err(GpuImageProblem::DataLength {
                found: 8,
                expected: 16
            })
        );
        let mut truncated = image(GpuImageFormat::Bc7).encode();
        truncated.pop();
        assert!(matches!(
            GpuImage::decode(&truncated),
            Err(GpuImageProblem::DataLength { .. })
        ));
    }

    #[test]
    fn other_files_versions_and_formats_are_refused() {
        assert_eq!(
            GpuImage::decode(b"\x89PNG\r\n\x1a\n and more bytes"),
            Err(GpuImageProblem::NotGpuImage)
        );
        assert_eq!(GpuImage::decode(b"FTEX"), Err(GpuImageProblem::NotGpuImage));
        let mut bytes = image(GpuImageFormat::Bc4).encode();
        bytes[VERSION_AT] = 2;
        assert_eq!(
            GpuImage::decode(&bytes),
            Err(GpuImageProblem::Version { found: 2 })
        );
        bytes[VERSION_AT] = 1;
        bytes[FORMAT_AT] = 9;
        assert_eq!(
            GpuImage::decode(&bytes),
            Err(GpuImageProblem::UnknownFormat { code: 9 })
        );
    }
}
