//! Tests of the PNG images: every colour type and bit depth gives 8-bit RGBA pixels.

mod common;

use fresnel_assets::{AssetLoader, ImageError, ImageLoader};
use png::{BitDepth, ColorType};

use common::{encode_png, encode_rgba};

fn decode(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let image = ImageLoader.load(bytes).unwrap();
    (image.width(), image.height(), image.pixels().to_vec())
}

#[test]
fn rgba_is_kept() {
    let pixels = [1, 2, 3, 4, 5, 6, 7, 8];
    assert_eq!(decode(&encode_rgba(1, 2, &pixels)), (1, 2, pixels.to_vec()));
}

#[test]
fn rgb_gets_an_opaque_alpha() {
    let bytes = encode_png(
        2,
        1,
        ColorType::Rgb,
        BitDepth::Eight,
        |_| {},
        &[1, 2, 3, 4, 5, 6],
    );
    assert_eq!(decode(&bytes), (2, 1, vec![1, 2, 3, 255, 4, 5, 6, 255]));
}

#[test]
fn grey_is_spread_to_the_three_colours() {
    let bytes = encode_png(
        2,
        1,
        ColorType::Grayscale,
        BitDepth::Eight,
        |_| {},
        &[10, 20],
    );
    assert_eq!(
        decode(&bytes),
        (2, 1, vec![10, 10, 10, 255, 20, 20, 20, 255])
    );
}

#[test]
fn grey_with_alpha_keeps_its_alpha() {
    let bytes = encode_png(
        2,
        1,
        ColorType::GrayscaleAlpha,
        BitDepth::Eight,
        |_| {},
        &[10, 0, 20, 200],
    );
    assert_eq!(decode(&bytes), (2, 1, vec![10, 10, 10, 0, 20, 20, 20, 200]));
}

#[test]
fn low_bit_grey_is_expanded() {
    // Two pixels of 4 bits, 0x0 and 0xF, in one byte.
    let bytes = encode_png(2, 1, ColorType::Grayscale, BitDepth::Four, |_| {}, &[0x0F]);
    assert_eq!(
        decode(&bytes),
        (2, 1, vec![0, 0, 0, 255, 255, 255, 255, 255])
    );
}

#[test]
fn a_palette_with_transparency_is_expanded() {
    let bytes = encode_png(
        2,
        1,
        ColorType::Indexed,
        BitDepth::Eight,
        |encoder| {
            encoder.set_palette(vec![1, 2, 3, 4, 5, 6]);
            encoder.set_trns(vec![128]);
        },
        &[0, 1],
    );
    // The second colour has no entry in the transparency chunk: it is opaque.
    assert_eq!(decode(&bytes), (2, 1, vec![1, 2, 3, 128, 4, 5, 6, 255]));
}

#[test]
fn sixteen_bit_samples_are_reduced() {
    let pixel = [0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xDE, 0xF0];
    let bytes = encode_png(1, 1, ColorType::Rgba, BitDepth::Sixteen, |_| {}, &pixel);
    // The most significant byte of each sample is kept.
    assert_eq!(decode(&bytes), (1, 1, vec![0x12, 0x56, 0x9A, 0xDE]));
}

#[test]
fn bytes_that_are_not_a_png_fail() {
    assert!(matches!(
        ImageLoader.load(b"not a png"),
        Err(ImageError::Png(_))
    ));
}
