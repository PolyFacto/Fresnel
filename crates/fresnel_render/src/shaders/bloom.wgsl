// The bloom's steps (`bloom_pass.rs`, ADR 0046), after Jimenez, "Next Generation Post Processing in Call of Duty:
// Advanced Warfare", 2014: the light buffer brought down to a chain of levels, each half the size of the one
// before, then back up, each level adding the coarser one blurred. Follows `screen_triangle.wgsl` and
// `filters.wgsl`.

// What the step reads: the light buffer, or a level of the chain.
@group(0) @binding(0)
var source: texture_2d<f32>;
// Blends the four nearest texels, stretches the edges.
@group(0) @binding(1)
var source_sampler: sampler;

// `StepSettings` in `bloom_pass.rs`.
struct Step {
    // The size of a texel of the level drawn into, in texture coordinates.
    target_texel: vec2<f32>,
}

@group(0) @binding(2)
var<uniform> step: Step;

// What Jimenez's 13 samples weigh: the corners, the middles of the sides, the center, the inner four.
const CORNER_WEIGHT: f32 = 0.03125;
const SIDE_WEIGHT: f32 = 0.0625;
const CENTER_WEIGHT: f32 = 0.125;
const INNER_WEIGHT: f32 = 0.125;

// The texels of the light buffer the first step reads for a pixel, on a side: 6×6 at half its size, the 13 samples'
// reach; 4×4 at a quarter, the pixel's own.
const HALF_FOOTPRINT: i32 = 6;
const QUARTER_FOOTPRINT: i32 = 4;
// Texels of the light buffer per texel of the first level, on a side.
const HALF_SCALE: i32 = 2;
const QUARTER_SCALE: i32 = 4;
// The 13 samples' weights texel by texel, along a side of the 6×6 they reach: they are half the outer samples (a 3×3
// grid two texels apart, weighing 1 2 1 along a side), half the inner four (one texel off the center), each sample
// blending the 2×2 texels around the corner it falls on.
const HALF_OUTER_WEIGHTS: array<f32, 6> = array<f32, 6>(0.125, 0.125, 0.25, 0.25, 0.125, 0.125);
const HALF_INNER_WEIGHTS: array<f32, 6> = array<f32, 6>(0.0, 0.25, 0.25, 0.25, 0.25, 0.0);
// What the outer and the inner samples weigh, together.
const OUTER_SHARE: f32 = 0.5;

// Where the pixel at `position` of the level drawn into stands, in texture coordinates.
fn target_uv(position: vec4<f32>) -> vec2<f32> {
    return position.xy * step.target_texel;
}

// The source at `uv`, moved by `offset` of its texels `texel` wide: four texels blended when it falls on their
// corner.
fn tap(uv: vec2<f32>, texel: vec2<f32>, offset: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(source, source_sampler, uv + offset * texel, 0.0).rgb;
}

// How much a texel of the first step counts (Karis): the brighter, the less, so that a texel far brighter than all
// around it, a firefly (a highlight thinner than a pixel, landing on a pixel's center or not as it moves), spreads
// no more light than one about as bright as white, and does not flicker.
fn karis_weight(color: vec3<f32>) -> f32 {
    return 1.0 / (1.0 + luminance(color));
}

// The light buffer brought down to the first level at the pixel at `position`: the texels of `footprint` × `footprint`
// it reads, `scale` per texel of the level on a side, each weighted by its Karis weight, and with
// `is_filtered`, by the 13 samples' weights (else alike: a box).
fn downsample_texels(position: vec4<f32>, scale: i32, footprint: i32, is_filtered: bool) -> vec3<f32> {
    let pixel = vec2<i32>(position.xy);
    let origin = pixel * scale - (footprint - scale) / 2;
    let last = vec2<i32>(textureDimensions(source)) - 1;
    var outer = HALF_OUTER_WEIGHTS;
    var inner = HALF_INNER_WEIGHTS;
    var sum = vec3<f32>(0.0);
    var total = 0.0;
    for (var y = 0; y < footprint; y++) {
        for (var x = 0; x < footprint; x++) {
            let color = textureLoad(source, clamp(origin + vec2<i32>(x, y), vec2<i32>(0), last), 0).rgb;
            var weight = karis_weight(color);
            if is_filtered {
                weight *= OUTER_SHARE * outer[x] * outer[y] + (1.0 - OUTER_SHARE) * inner[x] * inner[y];
            }
            sum += color * weight;
            total += weight;
        }
    }
    return sum / total;
}

// The light buffer, at half its size: the first level. Every texel the 13 samples reach, read one by one so that
// each is weighted against fireflies.
@fragment
fn downsample_first(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(downsample_texels(position, HALF_SCALE, HALF_FOOTPRINT, true), 1.0);
}

// The light buffer, at a quarter of its size: the first level of `BloomResolution::Quarter`. The 4×4 texels of the
// pixel, alike, each weighted against fireflies: the 13 samples spaced for a halving would skip texels.
@fragment
fn downsample_first_quarter(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(downsample_texels(position, QUARTER_SCALE, QUARTER_FOOTPRINT, false), 1.0);
}

// The previous level, at half its size, by Jimenez's 13 samples, in texels of the source:
//
//     a . b . c
//     . j . k .
//     d . e . f
//     . l . m .
//     g . h . i
//
// Each sample on a corner blends four texels: every texel of 6×6 around the pixel counts, nothing between samples
// is skipped, so a small bright thing moving does not flicker.
@fragment
fn downsample_next(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = target_uv(position);
    let texel = 1.0 / vec2<f32>(textureDimensions(source));
    let corners = tap(uv, texel, vec2<f32>(-2.0, -2.0)) + tap(uv, texel, vec2<f32>(2.0, -2.0))
        + tap(uv, texel, vec2<f32>(-2.0, 2.0)) + tap(uv, texel, vec2<f32>(2.0, 2.0));
    let sides = tap(uv, texel, vec2<f32>(0.0, -2.0)) + tap(uv, texel, vec2<f32>(-2.0, 0.0))
        + tap(uv, texel, vec2<f32>(2.0, 0.0)) + tap(uv, texel, vec2<f32>(0.0, 2.0));
    let center = tap(uv, texel, vec2<f32>(0.0, 0.0));
    let inner = tap(uv, texel, vec2<f32>(-1.0, -1.0)) + tap(uv, texel, vec2<f32>(1.0, -1.0))
        + tap(uv, texel, vec2<f32>(-1.0, 1.0)) + tap(uv, texel, vec2<f32>(1.0, 1.0));
    let color = corners * CORNER_WEIGHT + sides * SIDE_WEIGHT + center * CENTER_WEIGHT + inner * INNER_WEIGHT;
    return vec4<f32>(color, 1.0);
}

// The coarser level, blurred: added to the level drawn into (the pipeline blends by addition).
@fragment
fn upsample(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(tent(source, source_sampler, target_uv(position)), 1.0);
}
