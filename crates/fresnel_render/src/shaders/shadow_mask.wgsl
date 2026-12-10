// The shadows as the passes after them read them (`shadow_pass.rs`, ADR 0053): the smoothed visibility of each
// channel at the shadows' resolution, brought to a pixel of the screen by blending the four nearest pixels of the
// shadows, weighed by how near they stand and by how near their depth is to the pixel's (`shadow_edges.wgsl`), so
// that a pillar's shadow does not spill over the edge of the floor behind it. Their normals, which the blur weighs
// already, are not read again: a quarter of the cost at the screen's resolution. The shader including it declares
// `SHADOW_MASK_GROUP`, the group it binds them as: the settings at binding 0, then the visibility and the front
// and back (`shadow_depth.wgsl`). Follows `shadow_settings.wgsl` and `shadow_edges.wgsl`.

@group(SHADOW_MASK_GROUP) @binding(0)
var<uniform> shadow: ShadowSettings;
@group(SHADOW_MASK_GROUP) @binding(1)
var shadow_visibility_texture: texture_2d<f32>;
@group(SHADOW_MASK_GROUP) @binding(2)
var shadow_depths: texture_2d<f32>;

// The least weight of the four pixels of the shadows showing a pixel's surface: below, none does, and the one
// nearest in depth stands for it.
const MIN_MASK_WEIGHT: f32 = 1e-3;

// Whether some channel holds a light's shadows this frame.
fn casts_shadows() -> bool {
    for (var channel = 0u; channel < SHADOW_CHANNELS; channel += 1u) {
        if u32(shadow.lights[channel].w) != NO_LIGHT {
            return true;
        }
    }
    return false;
}

// Per channel, how much of its light reaches `pixel` of the screen, which shows a surface of `depth`, as much as
// the channel's shadows show (`strengths`): 1 everywhere while no light casts shadows.
fn shadow_mask(pixel: vec2<i32>, depth: f32) -> vec4<f32> {
    if !casts_shadows() {
        return vec4<f32>(1.0);
    }
    // The pixel's center in the shadows' pixels, and the four whose centers surround it.
    let texel = (vec2<f32>(pixel) + 0.5) / f32(shadow.scale) - 0.5;
    let base = vec2<i32>(floor(texel));
    let fraction = texel - floor(texel);
    let last = vec2<i32>(textureDimensions(shadow_visibility_texture)) - 1;
    var sum = vec4<f32>(0.0);
    var weight = 0.0;
    var closest = vec4<f32>(1.0);
    var closest_apart = FAR_DEPTH;
    for (var y = 0; y <= 1; y++) {
        for (var x = 0; x <= 1; x++) {
            let corner = vec2<i32>(x, y);
            let at = clamp(base + corner, vec2<i32>(0), last);
            let other_depth = textureLoad(shadow_depths, at, 0).r;
            let visibility = textureLoad(shadow_visibility_texture, at, 0);
            let tap = bilinear_weight(corner, fraction) * depth_similarity(depth, other_depth);
            sum += visibility * tap;
            weight += tap;
            let apart = abs(other_depth - depth);
            if apart < closest_apart {
                closest_apart = apart;
                closest = visibility;
            }
        }
    }
    var visibility = closest;
    if weight >= MIN_MASK_WEIGHT {
        visibility = sum / weight;
    }
    return mix(vec4<f32>(1.0), visibility, shadow.strengths);
}
