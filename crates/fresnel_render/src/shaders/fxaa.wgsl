// FXAA (`smoothing_pass.rs`): each pixel on an edge of the image blended with its neighbor across the edge, by how far it
// lies from the edge's ends (Lottes, "FXAA", NVIDIA, 2009; its quality algorithm). Reads the frame's image,
// sRGB-encoded (`anti_aliasing_pass.rs`): contrasts as the eye sees them; adds the film grain to the result and
// dithers it into the surface. Follows `screen_triangle.wgsl`, `filters.wgsl`, `dither.wgsl` and `film_grain.wgsl`.

// Where the film grain is bound (`film_grain.wgsl`), after the image.
const FILM_GRAIN_GROUP: u32 = 1u;

@group(0) @binding(0)
var image_sampler: sampler;
@group(0) @binding(1)
var image: texture_2d<f32>;

// Contrast between a pixel and its neighbors below which it lies on no edge: at least this, in luma from 0 to 1
// (dark areas)...
const EDGE_THRESHOLD_MIN: f32 = 0.0625;
// ...and at least this share of the brightest neighbor's luma. Lottes' "high quality" settings.
const EDGE_THRESHOLD: f32 = 0.125;
// How much a pixel brighter or darker than all around it (a speck thinner than a pixel) is blended with them: 0
// keeps it, 1 blurs it away. Lottes' default.
const SUBPIXEL_QUALITY: f32 = 0.75;
// The share of the steepest gradient across the edge whose change marks the edge's end, searching along it.
const EDGE_END_GRADIENT_SHARE: f32 = 0.25;
// The steps searching along the edge for its ends, in pixels from where the last one stood: fine near the pixel,
// coarser farther (Lottes' extreme preset). An edge longer than their sum, 25 pixels each way, is taken as
// ending there.
const SEARCH_STEP_COUNT: u32 = 12u;
const SEARCH_STEPS: array<f32, 12> = array<f32, 12>(1.0, 1.0, 1.0, 1.0, 1.0, 1.5, 2.0, 2.0, 2.0, 2.0, 4.0, 8.0);
// The weights of a pixel's direct neighbors and of its corners in the average around it.
const NEIGHBOR_WEIGHT: f32 = 2.0;
const NEIGHBORHOOD_WEIGHTS: f32 = 12.0;

// The image's encoded color at `uv`, blending the four nearest texels.
fn color_at(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(image, image_sampler, uv, 0.0).rgb;
}

// The luma of the image at `uv`: the luminance of its encoded color, close to how bright the eye sees it.
fn luma_at(uv: vec2<f32>) -> f32 {
    return luminance(color_at(uv));
}

// The lumas around a pixel.
struct Neighborhood {
    center: f32,
    up: f32,
    down: f32,
    left: f32,
    right: f32,
    up_left: f32,
    up_right: f32,
    down_left: f32,
    down_right: f32,
}

// The lumas around `uv`, pixels `texel` apart.
fn neighborhood(uv: vec2<f32>, texel: vec2<f32>) -> Neighborhood {
    return Neighborhood(
        luma_at(uv),
        luma_at(uv + vec2<f32>(0.0, -texel.y)),
        luma_at(uv + vec2<f32>(0.0, texel.y)),
        luma_at(uv + vec2<f32>(-texel.x, 0.0)),
        luma_at(uv + vec2<f32>(texel.x, 0.0)),
        luma_at(uv - texel),
        luma_at(uv + vec2<f32>(texel.x, -texel.y)),
        luma_at(uv + vec2<f32>(-texel.x, texel.y)),
        luma_at(uv + texel),
    );
}

// Whether the edge through the pixel of `around` runs horizontally (its neighbors above and below differ most).
fn is_edge_horizontal(around: Neighborhood) -> bool {
    let horizontal = abs(around.up_left + around.down_left - 2.0 * around.left)
        + 2.0 * abs(around.up + around.down - 2.0 * around.center)
        + abs(around.up_right + around.down_right - 2.0 * around.right);
    let vertical = abs(around.up_left + around.up_right - 2.0 * around.up)
        + 2.0 * abs(around.left + around.right - 2.0 * around.center)
        + abs(around.down_left + around.down_right - 2.0 * around.down);
    return horizontal >= vertical;
}

// How far to move the pixel at `uv` across its edge, in pixels toward its steeper side, to blend it as the edge
// covers it: from 0 at the edge's ends to a half where it crosses the pixel's center. `across` is a pixel
// across the edge toward that side, `along` a pixel along it; `edge_luma` the luma halfway across the edge,
// `gradient` the steeper gradient across it.
fn edge_offset(uv: vec2<f32>, across: vec2<f32>, along: vec2<f32>, edge_luma: f32, gradient: f32, center: f32) -> f32 {
    let on_edge = uv + across * 0.5;
    let end_gradient = gradient * EDGE_END_GRADIENT_SHARE;
    var backward = on_edge;
    var forward = on_edge;
    var backward_change = 0.0;
    var forward_change = 0.0;
    var is_backward_done = false;
    var is_forward_done = false;
    for (var index = 0u; index < SEARCH_STEP_COUNT; index++) {
        if !is_backward_done {
            backward -= along * SEARCH_STEPS[index];
            backward_change = luma_at(backward) - edge_luma;
            is_backward_done = abs(backward_change) >= end_gradient;
        }
        if !is_forward_done {
            forward += along * SEARCH_STEPS[index];
            forward_change = luma_at(forward) - edge_luma;
            is_forward_done = abs(forward_change) >= end_gradient;
        }
        if is_backward_done && is_forward_done {
            break;
        }
    }
    let unit = along / dot(along, along);
    let backward_distance = dot(on_edge - backward, unit);
    let forward_distance = dot(forward - on_edge, unit);
    let is_backward_nearer = backward_distance < forward_distance;
    // The nearer end must change toward the pixel's side of the edge, or the pixel lies outside the step.
    let nearer_change = select(forward_change, backward_change, is_backward_nearer);
    if (nearer_change < 0.0) == (center < edge_luma) {
        return 0.0;
    }
    return 0.5 - min(backward_distance, forward_distance) / (backward_distance + forward_distance);
}

// The image at the pixel at `position`, smoothed along the edge it lies on, sRGB-encoded.
fn smoothed(position: vec2<f32>) -> vec3<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(image));
    let uv = position * texel;
    let around = neighborhood(uv, texel);
    let brightest = max(around.center, max(max(around.up, around.down), max(around.left, around.right)));
    let darkest = min(around.center, min(min(around.up, around.down), min(around.left, around.right)));
    let contrast = brightest - darkest;
    if contrast < max(EDGE_THRESHOLD_MIN, brightest * EDGE_THRESHOLD) {
        return color_at(uv);
    }
    let is_horizontal = is_edge_horizontal(around);
    // The neighbors across the edge, before and after the pixel.
    let before = select(around.left, around.up, is_horizontal);
    let after = select(around.right, around.down, is_horizontal);
    let is_before_steeper = abs(before - around.center) >= abs(after - around.center);
    let gradient = max(abs(before - around.center), abs(after - around.center));
    let pixel_across = select(vec2<f32>(texel.x, 0.0), vec2<f32>(0.0, texel.y), is_horizontal);
    let across = select(pixel_across, -pixel_across, is_before_steeper);
    let along = select(vec2<f32>(0.0, texel.y), vec2<f32>(texel.x, 0.0), is_horizontal);
    let edge_luma = 0.5 * (around.center + select(after, before, is_before_steeper));
    let edge = edge_offset(uv, across, along, edge_luma, gradient, around.center);
    // A speck brighter or darker than its whole neighborhood is blended however short its edge.
    let average = (NEIGHBOR_WEIGHT * (around.up + around.down + around.left + around.right) + around.up_left
        + around.up_right + around.down_left + around.down_right) / NEIGHBORHOOD_WEIGHTS;
    let speck = smoothstep(0.0, 1.0, saturate(abs(average - around.center) / contrast));
    let subpixel = speck * speck * SUBPIXEL_QUALITY;
    return color_at(uv + across * max(edge, subpixel));
}

@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(position.xy);
    return vec4<f32>(dither_encoded(grained(smoothed(position.xy), pixel), pixel), 1.0);
}
