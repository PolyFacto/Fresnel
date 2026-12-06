//! The encoding of the depth maps of the sprites: how a sample of a
//! [`DepthMap`](fresnel_assets::DepthMap) gives the depth added to its pixel.
//!
//! The constants are repeated in `sprite.wgsl`, which reads the samples.

/// The sample of a depth map that adds nothing to the depth of its pixel: the middle of the
/// range of 16 bits. A depth map all of it draws its sprite as without a depth map.
///
/// A depth map is a 16-bit grey PNG file of the size of the image of its sprite (see
/// [`DepthMap`](fresnel_assets::DepthMap)). Each sample is the depth added to the pixel of the
/// image at the same place, in tiles, on top of the depth that the position and the
/// [`Orientation`](crate::Orientation) of the sprite give it: `(sample - DEPTH_MAP_ZERO) /
/// DEPTH_MAP_SAMPLES_PER_TILE` (see [`depth_map_tiles`] and [`depth_map_sample`]). A sample above
/// it moves its pixel towards the camera, one below it away from the camera. The depth of a
/// pixel is the one of the texel under it, without filtering, and a [`Region`](crate::Region) of
/// the image takes the samples of the same region of its depth map.
pub const DEPTH_MAP_ZERO: u16 = 1 << 15;

/// How many samples of a depth map make one tile of depth: a sample is 1/2048 of a tile, and a
/// depth map adds from -16 tiles to just under +16 tiles.
pub const DEPTH_MAP_SAMPLES_PER_TILE: f32 = 2048.0;

/// The depth a sample of a depth map adds to its pixel, in tiles.
#[must_use]
pub fn depth_map_tiles(sample: u16) -> f32 {
    (f32::from(sample) - f32::from(DEPTH_MAP_ZERO)) / DEPTH_MAP_SAMPLES_PER_TILE
}

/// The sample of a depth map that adds `tiles` of depth to its pixel, rounded to the nearest
/// sample.
///
/// A depth beyond the range of the samples gives the first or the last one, and a depth that is
/// not a number gives [`DEPTH_MAP_ZERO`].
#[must_use]
pub fn depth_map_sample(tiles: f32) -> u16 {
    let sample = (tiles * DEPTH_MAP_SAMPLES_PER_TILE).round() + f32::from(DEPTH_MAP_ZERO);
    if sample.is_nan() {
        return DEPTH_MAP_ZERO;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the sample is clamped to the range of a `u16` first"
    )]
    let sample = sample.clamp(0.0, f32::from(u16::MAX)) as u16;
    sample
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_middle_sample_adds_nothing() {
        assert_eq!(depth_map_tiles(DEPTH_MAP_ZERO), 0.0);
        assert_eq!(depth_map_sample(0.0), DEPTH_MAP_ZERO);
        assert_eq!(DEPTH_MAP_ZERO, 32_768);
    }

    #[test]
    fn a_sample_is_a_2048th_of_a_tile() {
        assert_eq!(depth_map_tiles(DEPTH_MAP_ZERO + 2048), 1.0);
        assert_eq!(depth_map_tiles(DEPTH_MAP_ZERO - 1), -1.0 / 2048.0);
        assert_eq!(depth_map_tiles(0), -16.0);
        assert_eq!(depth_map_tiles(u16::MAX), 16.0 - 1.0 / 2048.0);
    }

    #[test]
    fn every_sample_goes_through_its_depth() {
        for sample in 0..=u16::MAX {
            assert_eq!(depth_map_sample(depth_map_tiles(sample)), sample);
        }
    }

    #[test]
    fn depths_are_rounded_to_the_nearest_sample() {
        let step = 1.0 / DEPTH_MAP_SAMPLES_PER_TILE;
        assert_eq!(depth_map_sample(1.4 * step), DEPTH_MAP_ZERO + 1);
        assert_eq!(depth_map_sample(-1.6 * step), DEPTH_MAP_ZERO - 2);
    }

    #[test]
    fn the_shader_reads_the_samples_with_the_same_encoding() {
        let shader = include_str!("sprite.wgsl");
        for (name, value) in [
            ("DEPTH_MAP_ZERO", f32::from(DEPTH_MAP_ZERO)),
            ("DEPTH_MAP_SAMPLES_PER_TILE", DEPTH_MAP_SAMPLES_PER_TILE),
        ] {
            let constant = format!("const {name}: f32 = {value:.1};");
            assert!(shader.contains(&constant), "{constant}");
        }
    }

    #[test]
    fn depths_out_of_the_range_are_clamped() {
        assert_eq!(depth_map_sample(100.0), u16::MAX);
        assert_eq!(depth_map_sample(f32::INFINITY), u16::MAX);
        assert_eq!(depth_map_sample(-16.5), 0);
        assert_eq!(depth_map_sample(f32::NEG_INFINITY), 0);
        assert_eq!(depth_map_sample(f32::NAN), DEPTH_MAP_ZERO);
    }
}
