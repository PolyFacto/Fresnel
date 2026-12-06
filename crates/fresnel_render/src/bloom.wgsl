// The bloom: the light of the brightest pixels of the HDR image, blurred down a chain of
// textures, each half the size of the one before, then back up, as in Call of Duty: Advanced
// Warfare (Jimenez, 2014) and Unity. The settings (`post.wgsl`) and the vertex shaders that
// cover the target (`fullscreen.wgsl`) are put before this source.

@group(0) @binding(0) var<uniform> post: Post;
@group(0) @binding(1) var source: texture_2d<f32>;
@group(0) @binding(2) var linear_clamp: sampler;

// Keeps the divisions of the threshold away from zero.
const EPSILON: f32 = 1e-5;
// The largest value a half float holds: the light that blooms is kept below it, so that a pixel
// beyond it, made infinite by the exposure or by many particles added up, blooms as a very bright
// one instead of spreading infinities, then NaNs, over the whole chain.
const HALF_MAX: f32 = 65504.0;

// A sample of the source at `uv`, moved by `offset` texels of the source.
fn tap(uv: vec2<f32>, offset: vec2<f32>) -> vec3<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(source));
    return textureSampleLevel(source, linear_clamp, uv + offset * texel, 0.0).rgb;
}

// The weight of a group of samples in the Karis average of the first step down, which keeps a
// lone very bright pixel from flickering as it moves: the brighter the group, the lighter.
fn karis_weight(color: vec3<f32>) -> f32 {
    return 1.0 / (1.0 + luminance(color));
}

// The part of `color` that blooms: what is above the threshold, and a part of what is just below
// it, in the soft knee, keeping its hue (the quadratic knee of Unity).
fn above_threshold(color: vec3<f32>) -> vec3<f32> {
    let brightness = max(color.r, max(color.g, color.b));
    var soft = clamp(brightness - post.threshold + post.knee, 0.0, 2.0 * post.knee);
    soft = soft * soft / (4.0 * post.knee + EPSILON);
    let part = max(soft, brightness - post.threshold) / max(brightness, EPSILON);
    return color * part;
}

// The 13 samples of a step down, which `down` and `prefilter` weigh: around the centre `e`, the
// four samples `j k l m` one texel away diagonally, and the others two texels away.
struct Taps {
    a: vec3<f32>, b: vec3<f32>, c: vec3<f32>,
    d: vec3<f32>, e: vec3<f32>, f: vec3<f32>,
    g: vec3<f32>, h: vec3<f32>, i: vec3<f32>,
    j: vec3<f32>, k: vec3<f32>,
    l: vec3<f32>, m: vec3<f32>,
}

fn taps(uv: vec2<f32>) -> Taps {
    return Taps(
        tap(uv, vec2<f32>(-2.0, -2.0)), tap(uv, vec2<f32>(0.0, -2.0)), tap(uv, vec2<f32>(2.0, -2.0)),
        tap(uv, vec2<f32>(-2.0, 0.0)), tap(uv, vec2<f32>(0.0, 0.0)), tap(uv, vec2<f32>(2.0, 0.0)),
        tap(uv, vec2<f32>(-2.0, 2.0)), tap(uv, vec2<f32>(0.0, 2.0)), tap(uv, vec2<f32>(2.0, 2.0)),
        tap(uv, vec2<f32>(-1.0, -1.0)), tap(uv, vec2<f32>(1.0, -1.0)),
        tap(uv, vec2<f32>(-1.0, 1.0)), tap(uv, vec2<f32>(1.0, 1.0)),
    );
}

// The five overlapping boxes of 2×2 samples of a step down and their weights: the centre box
// `j k l m` weighs half, the four corner boxes an eighth each.
const CENTRE_BOX: f32 = 0.5;
const CORNER_BOX: f32 = 0.125;

// The first step down, from the HDR image to the first texture of the chain: the image exposed,
// filtered by the Karis average of its five boxes, then the part of it above the threshold.
@fragment
fn prefilter(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    let t = taps(uv);
    let boxes = array<vec3<f32>, 5>(
        (t.j + t.k + t.l + t.m) * 0.25,
        (t.a + t.b + t.d + t.e) * 0.25,
        (t.b + t.c + t.e + t.f) * 0.25,
        (t.d + t.e + t.g + t.h) * 0.25,
        (t.e + t.f + t.h + t.i) * 0.25,
    );
    let box_weights = array<f32, 5>(CENTRE_BOX, CORNER_BOX, CORNER_BOX, CORNER_BOX, CORNER_BOX);
    var sum = vec3<f32>(0.0);
    var total = 0.0;
    for (var index = 0; index < 5; index += 1) {
        let exposed = min(boxes[index] * post.exposure, vec3<f32>(HALF_MAX));
        let weight = box_weights[index] * karis_weight(exposed);
        sum += exposed * weight;
        total += weight;
    }
    return vec4<f32>(above_threshold(sum / total), 1.0);
}

// A step down the chain: the 13 samples of the texture above, weighed by their five boxes.
@fragment
fn down(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    let t = taps(uv);
    let centre = (t.j + t.k + t.l + t.m) * (CENTRE_BOX / 4.0);
    let corners = (t.a + t.c + t.g + t.i) * (CORNER_BOX / 4.0)
        + (t.b + t.d + t.f + t.h) * (CORNER_BOX / 2.0)
        + t.e * CORNER_BOX;
    return vec4<f32>(centre + corners, 1.0);
}

// The 3×3 tent filter of a step up, one texel of the source apart: the light of the smaller
// texture, smoothed as it grows to the size of the target.
fn tent(uv: vec2<f32>) -> vec3<f32> {
    let edges = tap(uv, vec2<f32>(0.0, -1.0)) + tap(uv, vec2<f32>(-1.0, 0.0))
        + tap(uv, vec2<f32>(1.0, 0.0)) + tap(uv, vec2<f32>(0.0, 1.0));
    let corners = tap(uv, vec2<f32>(-1.0, -1.0)) + tap(uv, vec2<f32>(1.0, -1.0))
        + tap(uv, vec2<f32>(-1.0, 1.0)) + tap(uv, vec2<f32>(1.0, 1.0));
    return (tap(uv, vec2<f32>(0.0)) * 4.0 + edges * 2.0 + corners) / 16.0;
}

// A step up the chain: the smaller texture, filtered by the tent, which the pipeline mixes into
// the target by the scatter.
@fragment
fn up(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(tent(uv), 1.0);
}
