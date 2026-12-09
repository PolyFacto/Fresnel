//! BC7 blocks decoded into 8-bit pixels, following the BC7 specification (Khronos Data Format Specification,
//! "BC7"): eight modes, each splitting a block into subsets of pixels with their own endpoints.

use super::BLOCK_PIXELS;
use super::bc7_tables::{
    ANCHORS_2_OF_2, ANCHORS_2_OF_3, ANCHORS_3_OF_3, PARTITIONS_2, PARTITIONS_3,
};

/// How a mode lays its block out: the number of bits of each field.
#[derive(Clone, Copy)]
struct Mode {
    /// Subsets of pixels, each with its own two endpoints.
    subsets: usize,
    partition_bits: u32,
    /// Bits of the rotation swapping alpha with a color channel.
    rotation_bits: u32,
    /// Bits choosing which of the two index sets goes to the colors.
    index_selection_bits: u32,
    color_bits: u32,
    /// Bits of an endpoint's alpha; 0: the block is opaque.
    alpha_bits: u32,
    /// Whether each endpoint has a bit shared by its channels, below them.
    has_endpoint_bits: bool,
    /// Whether each subset has a bit shared by its two endpoints.
    has_subset_bits: bool,
    index_bits: u32,
    /// Bits of the second index set; 0: one set for every channel.
    second_index_bits: u32,
}

/// The eight modes, by number.
#[rustfmt::skip]
const MODES: [Mode; 8] = [
    Mode { subsets: 3, partition_bits: 4, rotation_bits: 0, index_selection_bits: 0, color_bits: 4, alpha_bits: 0, has_endpoint_bits: true, has_subset_bits: false, index_bits: 3, second_index_bits: 0 },
    Mode { subsets: 2, partition_bits: 6, rotation_bits: 0, index_selection_bits: 0, color_bits: 6, alpha_bits: 0, has_endpoint_bits: false, has_subset_bits: true, index_bits: 3, second_index_bits: 0 },
    Mode { subsets: 3, partition_bits: 6, rotation_bits: 0, index_selection_bits: 0, color_bits: 5, alpha_bits: 0, has_endpoint_bits: false, has_subset_bits: false, index_bits: 2, second_index_bits: 0 },
    Mode { subsets: 2, partition_bits: 6, rotation_bits: 0, index_selection_bits: 0, color_bits: 7, alpha_bits: 0, has_endpoint_bits: true, has_subset_bits: false, index_bits: 2, second_index_bits: 0 },
    Mode { subsets: 1, partition_bits: 0, rotation_bits: 2, index_selection_bits: 1, color_bits: 5, alpha_bits: 6, has_endpoint_bits: false, has_subset_bits: false, index_bits: 2, second_index_bits: 3 },
    Mode { subsets: 1, partition_bits: 0, rotation_bits: 2, index_selection_bits: 0, color_bits: 7, alpha_bits: 8, has_endpoint_bits: false, has_subset_bits: false, index_bits: 2, second_index_bits: 2 },
    Mode { subsets: 1, partition_bits: 0, rotation_bits: 0, index_selection_bits: 0, color_bits: 7, alpha_bits: 7, has_endpoint_bits: true, has_subset_bits: false, index_bits: 4, second_index_bits: 0 },
    Mode { subsets: 2, partition_bits: 6, rotation_bits: 0, index_selection_bits: 0, color_bits: 5, alpha_bits: 5, has_endpoint_bits: true, has_subset_bits: false, index_bits: 2, second_index_bits: 0 },
];

/// Interpolation weights, out of [`WEIGHT_TOTAL`], of indices of 2, 3 and 4 bits.
const WEIGHTS_2: [u32; 4] = [0, 21, 43, 64];
const WEIGHTS_3: [u32; 8] = [0, 9, 18, 27, 37, 46, 55, 64];
const WEIGHTS_4: [u32; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];
/// The weight of the second endpoint alone.
const WEIGHT_TOTAL: u32 = 64;
/// Bits of a decoded channel.
const CHANNEL_BITS: u32 = 8;
/// Channels of a pixel: red, green, blue, alpha.
const CHANNELS: usize = 4;
const ALPHA: usize = 3;
/// Most subsets of a block, and endpoints of a subset.
const MAX_SUBSETS: usize = 3;
const ENDPOINTS: usize = 2;

/// An endpoint's channels, before and after expansion to 8 bits.
type Endpoint = [u32; CHANNELS];

/// Reads a block's fields, from its lowest bit up.
struct Bits {
    block: u128,
    at: u32,
}

impl Bits {
    fn take(&mut self, count: u32) -> u32 {
        let value = (self.block >> self.at) & ((1 << count) - 1);
        self.at += count;
        value as u32
    }
}

/// The 16 pixels of a BC7 block, row after row: red, green, blue and alpha. A block of no mode (a reserved one)
/// decodes to 0, as GPUs decode it.
pub(super) fn decode_block(block: &[u8; 16]) -> [[u8; CHANNELS]; BLOCK_PIXELS] {
    let block = u128::from_le_bytes(*block);
    let mode_number = block.trailing_zeros();
    let Some(&mode) = MODES.get(mode_number as usize) else {
        return [[0; CHANNELS]; BLOCK_PIXELS];
    };
    let mut bits = Bits {
        block,
        at: mode_number + 1,
    };
    let partition = bits.take(mode.partition_bits) as usize;
    let rotation = bits.take(mode.rotation_bits);
    let index_selection = bits.take(mode.index_selection_bits);
    let endpoints = read_endpoints(&mut bits, mode);
    let subset_of = |pixel: usize| -> usize {
        match mode.subsets {
            1 => 0,
            2 => usize::from(PARTITIONS_2[partition][pixel]),
            _ => usize::from(PARTITIONS_3[partition][pixel]),
        }
    };
    let anchors = match mode.subsets {
        1 => [0, 0, 0],
        2 => [0, ANCHORS_2_OF_2[partition], 0],
        _ => [0, ANCHORS_2_OF_3[partition], ANCHORS_3_OF_3[partition]],
    };
    let indices: [u32; BLOCK_PIXELS] = std::array::from_fn(|pixel| {
        let is_anchor = usize::from(anchors[subset_of(pixel)]) == pixel;
        bits.take(mode.index_bits - u32::from(is_anchor))
    });
    let second_indices: [u32; BLOCK_PIXELS] = std::array::from_fn(|pixel| {
        if mode.second_index_bits == 0 {
            0
        } else {
            bits.take(mode.second_index_bits - u32::from(pixel == 0))
        }
    });
    std::array::from_fn(|pixel| {
        let [low, high] = endpoints[subset_of(pixel)];
        let (color, alpha) = if mode.second_index_bits == 0 {
            let index = (indices[pixel], mode.index_bits);
            (index, index)
        } else {
            let first = (indices[pixel], mode.index_bits);
            let second = (second_indices[pixel], mode.second_index_bits);
            if index_selection == 0 {
                (first, second)
            } else {
                (second, first)
            }
        };
        let mut pixel: [u8; CHANNELS] = std::array::from_fn(|channel| {
            let (index, index_bits) = if channel == ALPHA { alpha } else { color };
            interpolate(low[channel], high[channel], index, index_bits)
        });
        if rotation > 0 {
            pixel.swap(ALPHA, rotation as usize - 1);
        }
        pixel
    })
}

/// Reads the endpoints of every subset, with their shared bits, and expands them to 8 bits per channel.
fn read_endpoints(bits: &mut Bits, mode: Mode) -> [[Endpoint; ENDPOINTS]; MAX_SUBSETS] {
    let mut endpoints = [[[0; CHANNELS]; ENDPOINTS]; MAX_SUBSETS];
    for channel in 0..CHANNELS {
        let channel_bits = if channel == ALPHA {
            mode.alpha_bits
        } else {
            mode.color_bits
        };
        for subset in &mut endpoints[..mode.subsets] {
            for endpoint in subset {
                endpoint[channel] = bits.take(channel_bits);
            }
        }
    }
    let mut shared_bits = [[None; ENDPOINTS]; MAX_SUBSETS];
    for subset in &mut shared_bits[..mode.subsets] {
        if mode.has_endpoint_bits {
            for endpoint in subset.iter_mut() {
                *endpoint = Some(bits.take(1));
            }
        } else if mode.has_subset_bits {
            let bit = Some(bits.take(1));
            *subset = [bit; ENDPOINTS];
        }
    }
    for (subset, shared) in endpoints.iter_mut().zip(shared_bits) {
        for (endpoint, shared) in subset.iter_mut().zip(shared) {
            for (channel, value) in endpoint.iter_mut().enumerate() {
                let channel_bits = if channel == ALPHA {
                    mode.alpha_bits
                } else {
                    mode.color_bits
                };
                *value = if channel_bits == 0 {
                    u32::from(u8::MAX)
                } else {
                    match shared {
                        Some(bit) => expand((*value << 1) | bit, channel_bits + 1),
                        None => expand(*value, channel_bits),
                    }
                };
            }
        }
    }
    endpoints
}

/// A value of `bits` bits expanded to 8, its high bits repeated below it.
fn expand(value: u32, bits: u32) -> u32 {
    if bits >= CHANNEL_BITS {
        value
    } else {
        (value << (CHANNEL_BITS - bits)) | (value >> (2 * bits - CHANNEL_BITS))
    }
}

/// The value at index `index` of `index_bits` bits between the endpoints `low` and `high`.
fn interpolate(low: u32, high: u32, index: u32, index_bits: u32) -> u8 {
    let weights: &[u32] = match index_bits {
        2 => &WEIGHTS_2,
        3 => &WEIGHTS_3,
        _ => &WEIGHTS_4,
    };
    let weight = weights[index as usize];
    let value = ((WEIGHT_TOTAL - weight) * low + weight * high + WEIGHT_TOTAL / 2) / WEIGHT_TOTAL;
    u8::try_from(value).expect("between two 8-bit endpoints")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_expand_to_eight_bits_repeating_their_high_bits() {
        assert_eq!(expand(0b11111, 5), 255);
        assert_eq!(expand(0, 5), 0);
        assert_eq!(expand(0b10000, 5), 0b1000_0100);
        assert_eq!(expand(200, 8), 200);
    }

    #[test]
    fn a_reserved_block_decodes_to_zero() {
        assert_eq!(decode_block(&[0; 16]), [[0; CHANNELS]; BLOCK_PIXELS]);
    }

    #[test]
    fn a_mode_6_block_of_one_color_decodes_to_it() {
        // Mode 6: both endpoints 7-bit 127 with their bits 1, so 255 in every channel; indices 0.
        let mut block: u128 = 1 << 6;
        let mut at = 7;
        for _ in 0..CHANNELS * ENDPOINTS {
            block |= 127 << at;
            at += 7;
        }
        block |= 0b11 << at;
        assert_eq!(
            decode_block(&block.to_le_bytes()),
            [[u8::MAX; CHANNELS]; BLOCK_PIXELS]
        );
    }
}
