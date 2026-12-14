// The shadows as the passes after them read them (`shadow_pass.rs`, ADR 0053, ADR 0083): the smoothed visibility of
// each channel at the shadows' resolution, brought to a pixel of the screen by blending the four nearest pixels of
// the shadows, weighed by how near they stand and by how near their depth is to the pixel's (`shadow_edges.wgsl`),
// so that a pillar's shadow does not spill over the edge of the floor behind it; each light's from the channel each
// of them held it in, the pixel taking the lights of the one nearest in depth. Their normals, which the blur weighs
// already, are not read again: a quarter of the cost at the screen's resolution. The shader including it declares
// `SHADOW_MASK_GROUP`, the group it binds them as: the settings at binding 0, then the visibility, the front and
// back (`shadow_depth.wgsl`) and the slots of each pixel. Follows `shadow_settings.wgsl` and `shadow_edges.wgsl`.

@group(SHADOW_MASK_GROUP) @binding(0)
var<uniform> shadow: ShadowSettings;
@group(SHADOW_MASK_GROUP) @binding(1)
var shadow_visibility_texture: texture_2d<f32>;
@group(SHADOW_MASK_GROUP) @binding(2)
var shadow_depths: texture_2d<f32>;
@group(SHADOW_MASK_GROUP) @binding(3)
var shadow_slots: texture_2d<u32>;

// The least weight of the four pixels of the shadows showing a pixel's surface: below, none does, and the one
// nearest in depth stands for it.
const MIN_MASK_WEIGHT: f32 = 1e-3;

// The shadows at a pixel of the screen: the visibility of each channel's light, and whose (a pixel's slots,
// `shadow_settings.wgsl`).
struct ShadowMask {
    visibility: vec4<f32>,
    slots: u32,
}

// Per channel, how much of its light reaches `pixel` of the screen, which shows a surface of `depth`: no light's
// shadows while no light casts them.
fn shadow_mask(pixel: vec2<i32>, depth: f32) -> ShadowMask {
    if shadow.slot_count == 0u {
        return ShadowMask(vec4<f32>(1.0), NO_SLOTS);
    }
    // The pixel's center in the shadows' pixels, and the four whose centers surround it.
    let texel = (vec2<f32>(pixel) + 0.5) / f32(shadow.scale) - 0.5;
    let base = vec2<i32>(floor(texel));
    let fraction = texel - floor(texel);
    let last = vec2<i32>(textureDimensions(shadow_visibility_texture)) - 1;
    var taps: array<vec2<i32>, 4>;
    var depths: array<f32, 4>;
    var nearest = 0u;
    for (var tap = 0u; tap < 4u; tap += 1u) {
        let corner = vec2<i32>(i32(tap & 1u), i32(tap >> 1u));
        taps[tap] = clamp(base + corner, vec2<i32>(0), last);
        depths[tap] = textureLoad(shadow_depths, taps[tap], 0).r;
        if abs(depths[tap] - depth) < abs(depths[nearest] - depth) {
            nearest = tap;
        }
    }
    let slots = textureLoad(shadow_slots, taps[nearest], 0).r;
    var sum = vec4<f32>(0.0);
    var weight = vec4<f32>(0.0);
    for (var tap = 0u; tap < 4u; tap += 1u) {
        let corner = vec2<i32>(i32(tap & 1u), i32(tap >> 1u));
        let held = matched(
            textureLoad(shadow_visibility_texture, taps[tap], 0),
            textureLoad(shadow_slots, taps[tap], 0).r,
            slots,
        );
        let tap_weight = held.found * (bilinear_weight(corner, fraction) * depth_similarity(depth, depths[tap]));
        sum += held.values * tap_weight;
        weight += tap_weight;
    }
    let nearest_visibility = textureLoad(shadow_visibility_texture, taps[nearest], 0);
    let is_weighed = weight >= vec4<f32>(MIN_MASK_WEIGHT);
    let visibility = select(nearest_visibility, sum / max(weight, vec4<f32>(MIN_MASK_WEIGHT)), is_weighed);
    return ShadowMask(visibility, slots);
}

// How much of the light casting shadows from `slot` reaches a pixel of shadow mask `mask`: all of it for
// `NO_SHADOW`, and where the pixel does not cast its shadows (more lights lighting it than it casts the shadows of).
fn shadow_visibility(mask: ShadowMask, slot: u32) -> f32 {
    return matched_slot(mask.visibility, slots_of(mask.slots), slot).x;
}
