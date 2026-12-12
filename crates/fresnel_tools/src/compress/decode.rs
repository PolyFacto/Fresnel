//! Images stored for the GPU decoded back into pixels, as the GPU decodes them: to measure what compression lost.

mod bc7;
mod bc7_tables;

use fresnel_assets::{BLOCK_SIDE_PX, GpuImage, GpuImageFormat, Storage};

/// Pixels of a block.
const BLOCK_PIXELS: usize = (BLOCK_SIDE_PX * BLOCK_SIDE_PX) as usize;
/// Bytes of a BC4 block, one channel: two endpoints, then 3-bit indices.
const BC4_BLOCK_BYTES: usize = 8;
/// Bits of a BC4 index.
const BC4_INDEX_BITS: u32 = 3;
/// Largest value of an 8-bit channel, the 1 of a normalized value.
const CHANNEL_MAX: f32 = u8::MAX as f32;

/// Channels each pixel of `format` decodes into: 4 for BC7 and RGBA, 1 for BC4, 2 for RG.
pub(crate) fn channels(format: GpuImageFormat) -> usize {
    match format {
        GpuImageFormat::Bc7Srgb
        | GpuImageFormat::Bc7
        | GpuImageFormat::Rgba8Srgb
        | GpuImageFormat::Rgba8 => 4,
        GpuImageFormat::Bc4 => 1,
        GpuImageFormat::Rg8 => 2,
    }
}

/// The pixels of `level` of `image`, row after row from the top left corner, each its [`channels`] values from 0
/// to 1 (sRGB-encoded colors stay encoded).
pub(crate) fn decode(image: &GpuImage, level: u32) -> Vec<f32> {
    let format = image.format();
    let data = image.level_data(level);
    let Storage::Blocks { bytes: block_bytes } = format.storage() else {
        return data
            .iter()
            .map(|&byte| f32::from(byte) / CHANNEL_MAX)
            .collect();
    };
    let channels = channels(format);
    let (width, height) = image.level_size(level);
    let width = width as usize;
    let mut pixels = vec![0.0; width * height as usize * channels];
    let blocks_per_row = width / BLOCK_SIDE_PX as usize;
    let side = BLOCK_SIDE_PX as usize;
    for (index, block) in data.chunks_exact(block_bytes).enumerate() {
        let decoded = decode_block(format, block);
        let (left, top) = (
            (index % blocks_per_row) * side,
            (index / blocks_per_row) * side,
        );
        for (pixel, values) in decoded.chunks_exact(channels).enumerate() {
            let (x, y) = (left + pixel % side, top + pixel / side);
            let at = (y * width + x) * channels;
            pixels[at..at + channels].copy_from_slice(values);
        }
    }
    pixels
}

/// The 16 pixels of one block of `format`, a block-compressed format, row after row, their channels side by
/// side.
fn decode_block(format: GpuImageFormat, block: &[u8]) -> Vec<f32> {
    match format {
        GpuImageFormat::Bc4 => decode_bc4(block).to_vec(),
        GpuImageFormat::Rg8 | GpuImageFormat::Rgba8Srgb | GpuImageFormat::Rgba8 => {
            unreachable!("{format:?} is stored by pixels, not by blocks")
        }
        GpuImageFormat::Bc7Srgb | GpuImageFormat::Bc7 => bc7::decode_block(
            block
                .try_into()
                .expect("BC7 blocks are 16 bytes, as the format says"),
        )
        .iter()
        .flatten()
        .map(|&channel| f32::from(channel) / CHANNEL_MAX)
        .collect(),
    }
}

/// The 16 values of a BC4 block (unsigned): two 8-bit endpoints, then a 3-bit index per pixel into a palette of
/// 8 values between them, or of 6 values and the extremes 0 and 1 when the first endpoint is not the larger.
fn decode_bc4(block: &[u8]) -> [f32; BLOCK_PIXELS] {
    /// Values interpolated between the endpoints, when the first is the larger, and otherwise.
    const STEPS_WIDE: f32 = 7.0;
    const STEPS_NARROW: f32 = 5.0;
    /// Index of the narrow palette's 0, then 1.
    const NARROW_ZERO: u64 = 6;
    const NARROW_ONE: u64 = 7;
    let (first, second) = (f32::from(block[0]), f32::from(block[1]));
    let mut index_bytes = [0; 8];
    index_bytes[..6].copy_from_slice(&block[2..BC4_BLOCK_BYTES]);
    let indices = u64::from_le_bytes(index_bytes);
    let mask = (1 << BC4_INDEX_BITS) - 1;
    std::array::from_fn(|pixel| {
        let index = (indices >> (pixel as u32 * BC4_INDEX_BITS)) & mask;
        let value = match index {
            0 => first,
            1 => second,
            _ if first > second => {
                let weight = (index - 1) as f32;
                ((STEPS_WIDE - weight) * first + weight * second) / STEPS_WIDE
            }
            NARROW_ZERO => 0.0,
            NARROW_ONE => CHANNEL_MAX,
            _ => {
                let weight = (index - 1) as f32;
                ((STEPS_NARROW - weight) * first + weight * second) / STEPS_NARROW
            }
        };
        value / CHANNEL_MAX
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A BC4 block of endpoints `first` and `second`, every pixel's index `index`.
    fn bc4_block(first: u8, second: u8, index: u64) -> [u8; BC4_BLOCK_BYTES] {
        let indices = (0..BLOCK_PIXELS as u32)
            .fold(0, |bits, pixel| bits | (index << (pixel * BC4_INDEX_BITS)));
        let mut block = [0; BC4_BLOCK_BYTES];
        block[0] = first;
        block[1] = second;
        block[2..].copy_from_slice(&u64::to_le_bytes(indices)[..6]);
        block
    }

    /// Whether every value of `values` is `expected`, within rounding.
    fn are_all(values: [f32; BLOCK_PIXELS], expected: f32) -> bool {
        values
            .iter()
            .all(|value| (value - expected).abs() < f32::EPSILON)
    }

    #[test]
    fn bc4_interpolates_eight_values_between_decreasing_endpoints() {
        let block = bc4_block(255, 0, 4);
        // Index 4 is the third value between them: 3/7 of the way from the first endpoint.
        assert!(are_all(decode_bc4(&block), 4.0 / 7.0));
        assert_eq!(
            decode_bc4(&bc4_block(200, 10, 1)),
            [10.0 / 255.0; BLOCK_PIXELS]
        );
    }

    #[test]
    fn bc4_has_zero_and_one_between_increasing_endpoints() {
        assert_eq!(decode_bc4(&bc4_block(10, 200, 6)), [0.0; BLOCK_PIXELS]);
        assert_eq!(decode_bc4(&bc4_block(10, 200, 7)), [1.0; BLOCK_PIXELS]);
        // Index 2 is the first value between them: 1/5 of the way from the first endpoint.
        assert!(are_all(decode_bc4(&bc4_block(0, 255, 2)), 1.0 / 5.0));
    }

    #[test]
    fn blocks_land_where_they_lie_in_the_image() {
        // Two BC4 blocks side by side: the left one 0, the right one 1.
        let mut data = bc4_block(0, 0, 0).to_vec();
        data.extend(bc4_block(255, 255, 0));
        let image = GpuImage::new(GpuImageFormat::Bc4, 8, 4, 1, data).expect("two blocks");
        let pixels = decode(&image, 0);
        assert_eq!(pixels.len(), 32);
        for (pixel, value) in pixels.iter().enumerate() {
            let expected = if pixel % 8 < 4 { 0.0 } else { 1.0 };
            assert_eq!(*value, expected, "pixel {pixel}");
        }
    }

    #[test]
    fn each_level_decodes_from_its_own_blocks() {
        // 8 × 8 pixels then 4 × 4: four blocks of 0, then one of 1.
        let mut data = bc4_block(0, 0, 0).repeat(4);
        data.extend(bc4_block(255, 255, 0));
        let image = GpuImage::new(GpuImageFormat::Bc4, 8, 8, 2, data).expect("five blocks");
        assert_eq!(decode(&image, 0), [0.0; 64]);
        assert_eq!(decode(&image, 1), [1.0; BLOCK_PIXELS]);
    }
}
