// Filters shared by the bloom (`bloom_pass.rs`) and the output (`output_pass.rs`): the brightness of a linear
// color, and the tent filter bringing a level of the bloom up to a finer one.

// Weights of red, green and blue in the brightness of a linear color (Rec. 709).
const LUMINANCE_WEIGHTS: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);

// Where the tent filter's four samples fall, in texels from its center: each blends the four texels around it.
const TENT_OFFSETS: array<vec2<f32>, 4> = array<vec2<f32>, 4>(
    vec2<f32>(-0.5, -0.5),
    vec2<f32>(0.5, -0.5),
    vec2<f32>(-0.5, 0.5),
    vec2<f32>(0.5, 0.5),
);
// Samples of the tent filter.
const TENT_TAPS: u32 = 4u;

// The brightness of the linear `color`.
fn luminance(color: vec3<f32>) -> f32 {
    return dot(color, LUMINANCE_WEIGHTS);
}

// `source` at `uv`, blurred by a tent filter over 3×3 of its texels: what a level of the bloom adds to the finer
// one (Jimenez, "Next Generation Post Processing in Call of Duty: Advanced Warfare", 2014). Four samples half a
// texel from the center, each blending four texels: centered on a texel, exactly the tent's weights (1 2 1, 2 4 2,
// 1 2 1, over 16) in four samples instead of nine; between texels, as smooth.
fn tent(source: texture_2d<f32>, source_sampler: sampler, uv: vec2<f32>) -> vec3<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(source));
    var sum = vec3<f32>(0.0);
    for (var index = 0u; index < TENT_TAPS; index++) {
        sum += textureSampleLevel(source, source_sampler, uv + TENT_OFFSETS[index] * texel, 0.0).rgb;
    }
    return sum / f32(TENT_TAPS);
}
