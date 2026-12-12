//! Images stored as the GPU reads them, in the engine's own file format (`.ftex`, ADR 0041, ADR 0048): the pages
//! of packed sprites, mostly block-compressed, with their mipmaps, written by `fresnel_tools pack` and copied to
//! the GPU as they are.

use std::fmt;

/// The first bytes of every `.ftex` file.
const MAGIC: [u8; 4] = *b"FTEX";
/// The version of the format this build writes and reads: 2 added the mipmap levels.
const VERSION: u16 = 2;
/// Bytes of the header: magic, version, format, width, height, levels.
const HEADER_BYTES: usize = 20;
/// Where the header's fields start, in bytes: the version and format are 16-bit, the sides and levels 32-bit.
const VERSION_AT: usize = 4;
const FORMAT_AT: usize = 6;
const WIDTH_AT: usize = 8;
const HEIGHT_AT: usize = 12;
const LEVELS_AT: usize = 16;
/// Side of the square blocks block-compressed formats encode together, in pixels: the sides of every level of a
/// [`GpuImage`] are multiples of it.
pub const BLOCK_SIDE_PX: u32 = 4;
/// Most levels a [`GpuImage`] holds: down to one block from a side of 16,384 pixels, twice what GPUs hold.
pub const MAX_LEVELS: u32 = 13;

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
    /// Red, green, blue and alpha, 8 bits each, uncompressed, colors sRGB-encoded: 4 bytes per pixel, row after
    /// row.
    Rgba8Srgb,
    /// Red, green, blue and alpha, 8 bits each, uncompressed, linear values: 4 bytes per pixel.
    Rgba8,
}

impl GpuImageFormat {
    /// Every format, in the order of their codes in the file.
    const ALL: [Self; 6] = [
        Self::Bc7Srgb,
        Self::Bc7,
        Self::Bc4,
        Self::Rg8,
        Self::Rgba8Srgb,
        Self::Rgba8,
    ];

    /// How it stores pixels.
    #[must_use]
    pub fn storage(self) -> Storage {
        match self {
            Self::Bc7Srgb | Self::Bc7 => Storage::Blocks { bytes: 16 },
            Self::Bc4 => Storage::Blocks { bytes: 8 },
            Self::Rg8 => Storage::Pixels { bytes: 2 },
            Self::Rgba8Srgb | Self::Rgba8 => Storage::Pixels { bytes: 4 },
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
            Self::Rgba8Srgb => "RGBA 8 bits sRGB",
            Self::Rgba8 => "RGBA 8 bits",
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
/// blocks after row of blocks (or row of pixels after row of pixels, uncompressed), and its mipmaps: each level
/// half the previous one's width and height, level after level from the full size. The sides of every level are
/// multiples of [`BLOCK_SIDE_PX`].
///
/// Saved as a `.ftex` file: a 20-byte header (`FTEX`, the format's version, the pixel format, the width and the
/// height of the first level, the number of levels, little endian) followed by the blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuImage {
    format: GpuImageFormat,
    width: u32,
    height: u32,
    levels: u32,
    data: Vec<u8>,
}

impl GpuImage {
    /// An image of `width` × `height` pixels of `format` and its mipmaps, `levels` in all, made of `data`: the
    /// levels one after the other, from the full size.
    ///
    /// # Errors
    ///
    /// [`GpuImageProblem::Levels`] if `levels` is 0 or above [`MAX_LEVELS`], [`GpuImageProblem::Size`] if a side
    /// is 0 or not a multiple of [`GpuImage::side_multiple_px`], [`GpuImageProblem::DataLength`] if `data` does
    /// not hold the levels' pixels exactly.
    pub fn new(
        format: GpuImageFormat,
        width: u32,
        height: u32,
        levels: u32,
        data: Vec<u8>,
    ) -> Result<Self, GpuImageProblem> {
        if !(1..=MAX_LEVELS).contains(&levels) {
            return Err(GpuImageProblem::Levels { found: levels });
        }
        let multiple = Self::side_multiple_px(levels);
        let is_whole = |side: u32| side > 0 && side.is_multiple_of(multiple);
        if !(is_whole(width) && is_whole(height)) {
            return Err(GpuImageProblem::Size {
                width,
                height,
                levels,
            });
        }
        let expected = (0..levels)
            .map(|level| format.data_bytes(width >> level, height >> level))
            .sum();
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
            levels,
            data,
        })
    }

    /// What the sides of an image of `levels` levels are multiples of, in pixels: its smallest level is whole
    /// blocks. 4 for one level, 16 for three.
    ///
    /// # Panics
    ///
    /// If `levels` is 0 or above [`MAX_LEVELS`].
    #[must_use]
    pub fn side_multiple_px(levels: u32) -> u32 {
        assert!((1..=MAX_LEVELS).contains(&levels), "{levels} levels");
        BLOCK_SIDE_PX << (levels - 1)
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
    /// read, or levels, a size and data that do not match.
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
        Self::new(
            format,
            u32_at(WIDTH_AT),
            u32_at(HEIGHT_AT),
            u32_at(LEVELS_AT),
            data.to_vec(),
        )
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
        bytes.extend_from_slice(&self.levels.to_le_bytes());
        bytes.extend_from_slice(&self.data);
        bytes
    }

    /// How its pixels are stored.
    #[must_use]
    pub fn format(&self) -> GpuImageFormat {
        self.format
    }

    /// Width of the first level, in pixels.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height of the first level, in pixels.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Levels it holds: the full size and its mipmaps.
    #[must_use]
    pub fn levels(&self) -> u32 {
        self.levels
    }

    /// Width and height of `level`, from 0, the full size, in pixels.
    #[must_use]
    pub fn level_size(&self, level: u32) -> (u32, u32) {
        (self.width >> level, self.height >> level)
    }

    /// The pixels of every level, as the GPU reads them: level after level, each row of blocks after row of
    /// blocks from the top left corner, or row of pixels after row of pixels.
    #[must_use]
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// The pixels of `level`, as [`data`](Self::data) holds them.
    ///
    /// # Panics
    ///
    /// If the image has no such level.
    #[must_use]
    pub fn level_data(&self, level: u32) -> &[u8] {
        assert!(level < self.levels, "level {level} of {}", self.levels);
        let bytes = |level: u32| {
            let (width, height) = self.level_size(level);
            self.format.data_bytes(width, height)
        };
        let start = (0..level).map(bytes).sum();
        &self.data[start..start + bytes(level)]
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
    /// No level, or more than [`MAX_LEVELS`].
    Levels {
        /// Levels the image would have.
        found: u32,
    },
    /// A side is 0, or its smallest level is not whole blocks.
    Size {
        /// Width, in pixels.
        width: u32,
        /// Height, in pixels.
        height: u32,
        /// Levels it holds.
        levels: u32,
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
            Self::Levels { found } => {
                write!(f, "{found} levels, where 1 to {MAX_LEVELS} are read")
            }
            Self::Size {
                width,
                height,
                levels,
            } => write!(
                f,
                "{width}×{height} px in {levels} level(s): each side must be a multiple of {}, above 0",
                GpuImage::side_multiple_px(*levels)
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

    /// A 32 × 16 image of `format` and its two mipmaps, whose bytes count up.
    fn image(format: GpuImageFormat) -> GpuImage {
        let bytes = format.data_bytes(32, 16) + format.data_bytes(16, 8) + format.data_bytes(8, 4);
        let data = (0..bytes).map(|byte| byte as u8).collect();
        GpuImage::new(format, 32, 16, 3, data).expect("the data fits")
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
    fn levels_follow_each_other_each_half_the_previous() {
        let image = image(GpuImageFormat::Bc4);
        assert_eq!(image.levels(), 3);
        assert_eq!(
            (0..3)
                .map(|level| image.level_size(level))
                .collect::<Vec<_>>(),
            [(32, 16), (16, 8), (8, 4)]
        );
        // BC4 blocks of 8 bytes: 32 blocks, then 8, then 2.
        assert_eq!(image.level_data(0), &image.data()[..256]);
        assert_eq!(image.level_data(1), &image.data()[256..320]);
        assert_eq!(image.level_data(2), &image.data()[320..]);
    }

    #[test]
    fn every_level_is_whole_blocks() {
        assert_eq!(GpuImage::side_multiple_px(1), BLOCK_SIDE_PX);
        assert_eq!(GpuImage::side_multiple_px(3), 16);
        for (width, height, levels) in [(0, 4, 1), (4, 0, 1), (6, 4, 1), (4, 10, 1), (8, 16, 3)] {
            assert_eq!(
                GpuImage::new(GpuImageFormat::Bc4, width, height, levels, Vec::new()),
                Err(GpuImageProblem::Size {
                    width,
                    height,
                    levels
                })
            );
        }
    }

    #[test]
    fn levels_are_one_to_the_most() {
        for levels in [0, MAX_LEVELS + 1] {
            assert_eq!(
                GpuImage::new(GpuImageFormat::Bc4, 4, 4, levels, Vec::new()),
                Err(GpuImageProblem::Levels { found: levels })
            );
        }
    }

    #[test]
    fn data_of_another_length_is_refused() {
        assert_eq!(
            GpuImage::new(GpuImageFormat::Bc7, 4, 4, 1, vec![0; 8]),
            Err(GpuImageProblem::DataLength {
                found: 8,
                expected: 16
            })
        );
        // Two levels of 8 × 8 then 4 × 4 pixels: 4 blocks, then 1.
        assert_eq!(
            GpuImage::new(GpuImageFormat::Bc7, 8, 8, 2, vec![0; 64]),
            Err(GpuImageProblem::DataLength {
                found: 64,
                expected: 80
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
            GpuImage::decode(b"\x89PNG\r\n\x1a\n and more bytes, beyond a header"),
            Err(GpuImageProblem::NotGpuImage)
        );
        assert_eq!(GpuImage::decode(b"FTEX"), Err(GpuImageProblem::NotGpuImage));
        let mut bytes = image(GpuImageFormat::Bc4).encode();
        // A file of version 1, before mipmaps.
        bytes[VERSION_AT] = 1;
        assert_eq!(
            GpuImage::decode(&bytes),
            Err(GpuImageProblem::Version { found: 1 })
        );
        bytes[VERSION_AT] = 2;
        bytes[FORMAT_AT] = 9;
        assert_eq!(
            GpuImage::decode(&bytes),
            Err(GpuImageProblem::UnknownFormat { code: 9 })
        );
    }
}
