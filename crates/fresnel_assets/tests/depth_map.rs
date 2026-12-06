//! Tests of the depth maps: 16-bit grey PNG files keep their samples, and the others fail.

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use fresnel_assets::{
    AssetConfig, AssetLoader, Assets, DepthMap, DepthMapError, DepthMapLoader, Image, LoadState,
};
use fresnel_jobs::{JobConfig, JobSystem};
use png::{BitDepth, ColorType};

use common::{encode_png, encode_rgba};

/// How long the test waits for a load before it fails.
const LOAD_TIMEOUT: Duration = Duration::from_secs(10);

/// Encodes a 16-bit grey PNG file of `width` by `height` pixels.
fn encode_grey16(width: u32, height: u32, samples: &[u16]) -> Vec<u8> {
    let data: Vec<u8> = samples.iter().flat_map(|s| s.to_be_bytes()).collect();
    encode_png(
        width,
        height,
        ColorType::Grayscale,
        BitDepth::Sixteen,
        |_| {},
        &data,
    )
}

#[test]
fn sixteen_bit_grey_keeps_every_sample() {
    let samples = [0, 1, 0x1234, 0x8000, 0xFFFE, 0xFFFF];
    let map = DepthMapLoader.load(&encode_grey16(3, 2, &samples)).unwrap();
    assert_eq!((map.width(), map.height()), (3, 2));
    assert_eq!(map.samples(), samples);
}

#[test]
fn other_colour_types_and_bit_depths_fail() {
    let files = [
        (
            encode_png(1, 1, ColorType::Grayscale, BitDepth::Eight, |_| {}, &[9]),
            ColorType::Grayscale,
            BitDepth::Eight,
        ),
        (
            encode_png(
                1,
                1,
                ColorType::GrayscaleAlpha,
                BitDepth::Sixteen,
                |_| {},
                &[1, 2, 3, 4],
            ),
            ColorType::GrayscaleAlpha,
            BitDepth::Sixteen,
        ),
        (
            encode_png(1, 1, ColorType::Rgb, BitDepth::Sixteen, |_| {}, &[0; 6]),
            ColorType::Rgb,
            BitDepth::Sixteen,
        ),
        (
            encode_rgba(1, 1, &[1, 2, 3, 4]),
            ColorType::Rgba,
            BitDepth::Eight,
        ),
    ];
    for (bytes, color, depth) in files {
        let error = DepthMapLoader.load(&bytes).unwrap_err();
        assert!(
            matches!(error, DepthMapError::NotSixteenBitGrey(c, d) if c == color && d == depth),
            "{error:?}"
        );
    }
}

#[test]
fn bytes_that_are_not_a_png_fail() {
    assert!(matches!(
        DepthMapLoader.load(b"not a png"),
        Err(DepthMapError::Png(_))
    ));
}

#[test]
fn assets_load_a_depth_map_and_an_image_from_the_same_extension() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(
        folder.path().join("wall_depth.png"),
        encode_grey16(2, 1, &[7, 0xFFFF]),
    )
    .unwrap();
    let jobs = Arc::new(JobSystem::new(JobConfig::default()).unwrap());
    let mut assets = Assets::new(jobs, AssetConfig::new(folder.path())).unwrap();

    let map = assets.load::<DepthMap>("wall_depth.png");
    let image = assets.load::<Image>("wall_depth.png");
    let start = Instant::now();
    while assets.state(map) == LoadState::Loading || assets.state(image) == LoadState::Loading {
        assert!(
            start.elapsed() < LOAD_TIMEOUT,
            "the files are still loading"
        );
        std::thread::sleep(Duration::from_millis(1));
        assets.update();
    }
    assert_eq!(assets.get(map).unwrap().samples(), [7, 0xFFFF]);
    // The image of the same file keeps the most significant byte of each sample.
    assert_eq!(
        assets.get(image).unwrap().pixels(),
        [0, 0, 0, 255, 255, 255, 255, 255]
    );
}
