// The shadows smoothed in space (`shadow_pass.rs`, ADR 0053, ADR 0083): what the history leaves of the noise
// blurred, along a row then along a column, over pixels showing the same surface only: a blur stopping where the
// depth jumps (a pillar's edge over the floor behind it) or the normal turns (the foot of a wall). Each light's
// shadows are blurred with the same light's around, in whichever channel the neighbor held it (`matched`), and
// nothing of a neighbor that did not cast them. Follows `view.wgsl`, `octahedral.wgsl`, `screen_triangle.wgsl`,
// `gbuffer.wgsl`, `light_records.wgsl`, `shadow_settings.wgsl`, `shadow_group.wgsl` and `shadow_edges.wgsl`.

// The visibility to blur: the history, or the rows already blurred.
@group(2) @binding(1)
var source: texture_2d<f32>;
// The front and the back of what the screen shows (`shadow_depth.wgsl`).
@group(2) @binding(2)
var depths: texture_2d<f32>;
// The normal and the motion of each pixel of the shadows (`shadow_depth.wgsl`).
@group(2) @binding(3)
var guide: texture_2d<f32>;
// The slots of each pixel (`shadow_march.wgsl`).
@group(2) @binding(4)
var slots: texture_2d<u32>;

// Pixels the blur reaches on each side, and the weight of each, from the center out: a binomial kernel, near a
// Gaussian.
const BLUR_REACH: i32 = 3;
const BLUR_WEIGHTS: array<f32, 4> = array<f32, 4>(20.0, 15.0, 6.0, 1.0);

// The visibility at the pixel of the shadows at `position`, blurred along `direction`.
fn blurred(position: vec2<f32>, direction: vec2<i32>) -> vec4<f32> {
    let cell = vec2<i32>(position.xy);
    let center = textureLoad(source, cell, 0);
    let depth = textureLoad(depths, cell, 0).r;
    if depth >= FAR_DEPTH {
        return center;
    }
    let normal = octahedral_decode(textureLoad(guide, cell, 0).rg);
    let wanted = textureLoad(slots, cell, 0).r;
    let last = vec2<i32>(textureDimensions(source)) - 1;
    var sum = center * BLUR_WEIGHTS[0];
    var weight = vec4<f32>(BLUR_WEIGHTS[0]);
    for (var offset = 1; offset <= BLUR_REACH; offset++) {
        for (var side = -1; side <= 1; side += 2) {
            let at = clamp(cell + direction * offset * side, vec2<i32>(0), last);
            let similarity = surface_similarity(
                depth,
                normal,
                textureLoad(depths, at, 0).r,
                octahedral_decode(textureLoad(guide, at, 0).rg),
            );
            let neighbor = matched(textureLoad(source, at, 0), textureLoad(slots, at, 0).r, wanted);
            let tap = neighbor.found * (BLUR_WEIGHTS[offset] * similarity);
            sum += neighbor.values * tap;
            weight += tap;
        }
    }
    return sum / weight;
}

@fragment
fn fragment_rows(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return blurred(position.xy, vec2<i32>(1, 0));
}

@fragment
fn fragment_columns(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return blurred(position.xy, vec2<i32>(0, 1));
}
