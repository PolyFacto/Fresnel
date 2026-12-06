// The settings of the post-processing of a frame, which the bloom and the tonemapping read
// (`PostUniform` in `post.rs`). It is put before their source (`BLOOM_SHADER` in `bloom.rs` and
// `TONEMAP_SHADER` in `hdr.rs`).

// The effects turned on in `Post.flags` (`flags` in `post.rs`).
const FLAG_EXPOSURE: u32 = 1u;
const FLAG_BLOOM: u32 = 2u;
const FLAG_GRADING: u32 = 4u;
const FLAG_VIGNETTE: u32 = 8u;

// The largest value a half float holds, as the HDR target and the textures of the bloom do: the
// light beyond it, infinite in the target, is brought back to it before the effects compute with
// it, so that it is shown as the brightest finite light instead of as values that are not numbers.
const HALF_MAX: f32 = 65504.0;

struct Post {
    // The effects turned on, from the `FLAG_*` constants.
    flags: u32,
    // The factor the image is multiplied by.
    exposure: f32,
    // The brightness from which a pixel blooms, after the exposure.
    threshold: f32,
    // The width of the soft knee below the threshold.
    knee: f32,
    // The linear colour of the bloom, times its intensity.
    bloom: vec4<f32>,
    // The white balance, then the colour filter.
    balance: mat3x3<f32>,
    // The power of the contrast around the middle grey.
    contrast: f32,
    // The factor of the saturation.
    saturation: f32,
    // How much the vignette reaches into the screen.
    vignette_reach: f32,
    // The power of the falloff of the vignette.
    vignette_power: f32,
    lift: vec4<f32>,
    inverse_gamma: vec4<f32>,
    gain: vec4<f32>,
    // The linear colour of the edges of the vignette.
    vignette_color: vec4<f32>,
}

// The luminance of a linear sRGB colour, by the weights of Rec. 709.
fn luminance(color: vec3<f32>) -> f32 {
    return dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
}
