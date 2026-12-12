// The sRGB encoding and the dithering of what the 8-bit surface shows, shared by the output (`output_pass.rs`) and the
// edge anti-aliasing (`fxaa_pass.rs`, `smaa_pass.rs`), whichever draws into the surface; the sRGB encoding also by an
// interface's triangles (`ui_pass.rs`).

// The sRGB transfer function's linear segment near black, its power above, and how it joins the two.
const SRGB_LINEAR_LIMIT: f32 = 0.0031308;
const SRGB_ENCODED_LIMIT: f32 = 0.04045;
const SRGB_LINEAR_SLOPE: f32 = 12.92;
const SRGB_GAMMA: f32 = 2.4;
const SRGB_OFFSET: f32 = 0.055;
// The steps between black and white of the surface's 8-bit channels, which the dithering's noise spans.
const SURFACE_STEPS: f32 = 255.0;
// PCG's multiplier, increment and output multiplier (Jarzynski and Olano, "Hash Functions for GPU Rendering",
// 2020), hashing a pixel into noise.
const PCG_MULTIPLIER: u32 = 747796405u;
const PCG_INCREMENT: u32 = 2891336453u;
const PCG_OUTPUT_MULTIPLIER: u32 = 277803737u;
// PCG's output permutation (RXS-M-XS): the top bits choosing a shift, its base, and the final shift.
const PCG_SELECT_SHIFT: u32 = 28u;
const PCG_BASE_SHIFT: u32 = 4u;
const PCG_FINAL_SHIFT: u32 = 22u;
// Bits of a hash.
const HASH_BITS: u32 = 32u;
// Bits of a hash a noise value keeps: as many as a float's mantissa holds exactly.
const NOISE_BITS: u32 = 24u;

// The sRGB encoding of `linear`, from 0 to 1: what the surface stores.
fn srgb_encode(linear: vec3<f32>) -> vec3<f32> {
    let curved = (1.0 + SRGB_OFFSET) * pow(linear, vec3<f32>(1.0 / SRGB_GAMMA)) - SRGB_OFFSET;
    return select(curved, linear * SRGB_LINEAR_SLOPE, linear <= vec3<f32>(SRGB_LINEAR_LIMIT));
}

// The linear color of the sRGB-encoded `encoded`, from 0 to 1.
fn srgb_decode(encoded: vec3<f32>) -> vec3<f32> {
    let curved = pow((encoded + SRGB_OFFSET) / (1.0 + SRGB_OFFSET), vec3<f32>(SRGB_GAMMA));
    return select(curved, encoded / SRGB_LINEAR_SLOPE, encoded <= vec3<f32>(SRGB_ENCODED_LIMIT));
}

// PCG's hash of `value`.
fn pcg(value: u32) -> u32 {
    let state = value * PCG_MULTIPLIER + PCG_INCREMENT;
    let word = ((state >> ((state >> PCG_SELECT_SHIFT) + PCG_BASE_SHIFT)) ^ state) * PCG_OUTPUT_MULTIPLIER;
    return (word >> PCG_FINAL_SHIFT) ^ word;
}

// A value from 0 to 1 of `hash`, evenly spread.
fn unit_noise(hash: u32) -> f32 {
    return f32(hash >> (HASH_BITS - NOISE_BITS)) / f32(1u << NOISE_BITS);
}

// The linear color the surface is given for the sRGB-encoded `encoded`, from 0 to 1, with noise of one 8-bit step
// at most added to it at `pixel`: the surface's rounding then breaks gradients' bands into grain too fine to see.
// Two even noises sum to a triangular one, whose grain does not vary with the color. Black and white stay exact.
fn dither_encoded(encoded: vec3<f32>, pixel: vec2<i32>) -> vec3<f32> {
    let first = pcg(u32(pixel.x) + pcg(u32(pixel.y)));
    let second = pcg(first);
    let noise = (unit_noise(first) + unit_noise(second) - 1.0) / SURFACE_STEPS;
    // Fades near black and white, so that they never turn grey.
    let room = min(encoded, 1.0 - encoded) * SURFACE_STEPS;
    return srgb_decode(saturate(encoded + noise * min(room, vec3<f32>(1.0))));
}

// `color`, linear from 0 to 1, dithered at `pixel` as `dither_encoded` does.
fn dither(color: vec3<f32>, pixel: vec2<i32>) -> vec3<f32> {
    return dither_encoded(srgb_encode(color), pixel);
}
