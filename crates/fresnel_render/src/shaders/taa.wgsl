// The temporal anti-aliasing (`taa_pass.rs`): the frame's light, lit through a camera moved within a pixel, filtered
// around each pixel's center, blended with what the pixel showed before, found where it stood through the motion the
// G-buffer holds, and kept within the colors around the pixel this frame, against trails. Into the light buffer, and
// the history the next frame reads. Follows `octahedral.wgsl`, `screen_triangle.wgsl`, `gbuffer.wgsl` and `filters.wgsl`.
//
// Karis, "High Quality Temporal Supersampling", 2014; Salvi, "An Excursion in Temporal Supersampling", 2016.

// Blends the history's four nearest texels (`screen_pass.rs`'s sampler binding).
@group(0) @binding(0)
var history_sampler: sampler;
// The frame's light, through the moved camera (`lighting_pass.rs`, multiplied by the exposure).
@group(0) @binding(1)
var lit_image: texture_2d<f32>;
// What each pixel showed at the previous frame: the blended light.
@group(0) @binding(2)
var history: texture_2d<f32>;

// `TaaSettings` in `taa_pass.rs`.
struct Settings {
    // How far the camera's jitter moved the frame, in pixels, right and down: the texel of a pixel holds what stands
    // that far before its center.
    jitter_px: vec2<f32>,
    // 1 when the history holds the previous frame, 0 when it holds nothing yet.
    has_history: u32,
}

@group(0) @binding(3)
var<uniform> settings: Settings;

// The share of the frame's light in what a pixel shows: the history keeps the rest, about the last twenty frames.
// The lower, the steadier a still picture, and the longer what changes without moving takes to show.
const CURRENT_SHARE: f32 = 0.05;
// How far the history may stray from the mean of the colors around the pixel, in their standard deviations, within
// the least and the most of them: the lower, the fewer trails, but the more the history is cut and the more the pixel
// shimmers.
const CLIP_SPREAD: f32 = 1.25;
// How fast a texel's weight in the frame's light of a pixel falls with its distance to the pixel's center, squared,
// in pixels: `exp(-FILTER_FALLOFF × distance²)`, the Gaussian nearest a Blackman-Harris window 3.3 pixels wide
// (Karis, 2014). One texel alone, wherever the jitter put it, made a pixel on a contrasted edge flip between both
// sides from frame to frame, and the picture pulse.
const FILTER_FALLOFF: f32 = 2.29;
// The smallest spread of the colors around a pixel the history is clipped to: where they are all the same, the
// history is brought to them.
const MIN_SPREAD: f32 = 1e-4;
// What `expand` divides by at least: the compressed luminance never reaches 1, but blends may bring it near.
const MIN_EXPANSION_DIVISOR: f32 = 1e-4;
// Beyond every compressed color's luma and chromas, which stay within -1 to 1.
const MAX_COMPRESSED: f32 = 1.0;
// The neighborhood read around each pixel: from -1 to 1 texel each way, 3×3.
const NEIGHBORHOOD_REACH: i32 = 1;
const NEIGHBORHOOD_TEXELS: f32 = 9.0;

// What the pass writes: the blended light, into the light buffer and into the history.
struct Blended {
    @location(0) light: vec4<f32>,
    @location(1) history: vec4<f32>,
}

// `color` brought within 0 to 1 by its luminance: a pixel far brighter than those around it weighs no more than
// they do in the blends, so that highlights neither flicker nor smear.
fn compress(color: vec3<f32>) -> vec3<f32> {
    return color / (1.0 + luminance(color));
}

// The linear color `compress` turned into `compressed`; blends of compressed colors may stray a little below zero,
// which no light is.
fn expand(compressed: vec3<f32>) -> vec3<f32> {
    return max(compressed, vec3<f32>(0.0)) / max(1.0 - luminance(compressed), MIN_EXPANSION_DIVISOR);
}

// `rgb` as luma and two chromas (YCoCg): the colors around a pixel spread least along these axes, so the box
// they fill holds them more tightly than in red, green and blue.
fn to_ycocg(rgb: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        dot(rgb, vec3<f32>(0.25, 0.5, 0.25)),
        dot(rgb, vec3<f32>(0.5, 0.0, -0.5)),
        dot(rgb, vec3<f32>(-0.25, 0.5, -0.25)),
    );
}

// The red, green and blue of `ycocg`.
fn to_rgb(ycocg: vec3<f32>) -> vec3<f32> {
    let red_and_blue = ycocg.x - ycocg.z;
    return vec3<f32>(red_and_blue + ycocg.y, ycocg.x + ycocg.z, red_and_blue - ycocg.y);
}

// `color` brought along the line to `center` into the box `spread` around it, if outside: clipping keeps the
// history's hue where clamping each axis would shift it.
fn clip_to_box(color: vec3<f32>, center: vec3<f32>, spread: vec3<f32>) -> vec3<f32> {
    let offset = color - center;
    let reach = abs(offset) / max(spread, vec3<f32>(MIN_SPREAD));
    let farthest = max(reach.x, max(reach.y, reach.z));
    if farthest > 1.0 {
        return center + offset / farthest;
    }
    return color;
}

// The history at `uv` of the screen, its four nearest texels blended.
fn history_at(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(history, history_sampler, uv, 0.0).rgb;
}

// The history at `uv`, filtered by a Catmull-Rom spline over 4×4 texels, in five bilinear samples (the corners'
// weights left out): sharper than one bilinear sample, which would blur the history a little more each frame.
fn history_catmull_rom(uv: vec2<f32>, size: vec2<f32>) -> vec3<f32> {
    let position = uv * size;
    let center = floor(position - 0.5) + 0.5;
    let f = position - center;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    // The middle texels in one bilinear sample, placed between them by their weights.
    let w12 = w1 + w2;
    let texel = 1.0 / size;
    let at0 = (center - 1.0) * texel;
    let at12 = (center + w2 / w12) * texel;
    let at3 = (center + 2.0) * texel;
    let color = history_at(vec2<f32>(at12.x, at0.y)) * w12.x * w0.y
        + history_at(vec2<f32>(at0.x, at12.y)) * w0.x * w12.y
        + history_at(at12) * w12.x * w12.y
        + history_at(vec2<f32>(at3.x, at12.y)) * w3.x * w12.y
        + history_at(vec2<f32>(at12.x, at3.y)) * w12.x * w3.y;
    let weight = w12.x * w0.y + w0.x * w12.y + w12.x * w12.y + w3.x * w12.y + w12.x * w3.y;
    // The spline overshoots at sharp edges: no light below zero.
    return max(color / weight, vec3<f32>(0.0));
}

@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> Blended {
    let pixel = vec2<i32>(position.xy);
    let last = vec2<i32>(textureDimensions(lit_image)) - 1;
    // The colors around the pixel, compressed, as YCoCg: their mean and spread, their least and most; the frame's
    // light at the pixel's center, each weighed by how far from it the jitter put it; and the nearest of them, whose
    // motion the pixel takes, so that an object's edge brings its history along with it.
    var sum = vec3<f32>(0.0);
    var square_sum = vec3<f32>(0.0);
    var low = vec3<f32>(MAX_COMPRESSED);
    var high = vec3<f32>(-MAX_COMPRESSED);
    var filtered = vec3<f32>(0.0);
    var weights = 0.0;
    var nearest_depth = FAR_DEPTH;
    var nearest = pixel;
    for (var y = -NEIGHBORHOOD_REACH; y <= NEIGHBORHOOD_REACH; y++) {
        for (var x = -NEIGHBORHOOD_REACH; x <= NEIGHBORHOOD_REACH; x++) {
            let neighbor = clamp(pixel + vec2<i32>(x, y), vec2<i32>(0), last);
            let color = to_ycocg(compress(textureLoad(lit_image, neighbor, 0).rgb));
            sum += color;
            square_sum += color * color;
            low = min(low, color);
            high = max(high, color);
            let apart = vec2<f32>(f32(x), f32(y)) - settings.jitter_px;
            let weight = exp(-FILTER_FALLOFF * dot(apart, apart));
            filtered += color * weight;
            weights += weight;
            let depth = load_depth(neighbor);
            if depth < nearest_depth {
                nearest_depth = depth;
                nearest = neighbor;
            }
        }
    }
    let mean = sum / NEIGHBORHOOD_TEXELS;
    let current = filtered / weights;
    let spread = sqrt(max(square_sum / NEIGHBORHOOD_TEXELS - mean * mean, vec3<f32>(0.0)));
    let size = vec2<f32>(textureDimensions(lit_image));
    let previous_uv = position.xy / size - load_motion(nearest);
    let was_on_screen = all(previous_uv >= vec2<f32>(0.0)) && all(previous_uv <= vec2<f32>(1.0));
    // Where the pixel was off the screen, or before the first frame, the frame's light alone.
    var blended = current;
    if settings.has_history != 0u && was_on_screen {
        let previous = to_ycocg(compress(history_catmull_rom(previous_uv, size)));
        let kept = clamp(clip_to_box(previous, mean, spread * CLIP_SPREAD), low, high);
        blended = mix(kept, current, CURRENT_SHARE);
    }
    let light = vec4<f32>(expand(to_rgb(blended)), 1.0);
    return Blended(light, light);
}
