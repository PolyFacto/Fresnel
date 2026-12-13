// The silhouettes of what shows through what hides it (`shows_through_pass.rs`, ADR 0076), blended over the frame:
// where a sprite showing through is hidden, its color, faint; around its hidden part, an outline of its color,
// opaque; nothing over the part that shows. Its color as it is, neither lit nor exposed. Follows
// `screen_triangle.wgsl`.

// The mask (`shows_through_mask.wgsl`): the color of the sprite showing through covering each pixel, and in alpha
// whether it is hidden there (1), shows (0.5), or none covers the pixel (0).
@group(0) @binding(0)
var mask: texture_2d<f32>;

// Alpha of the mask from which a pixel is hidden, and from which a sprite showing through covers it: halfway between
// the values the mask holds.
const HIDDEN_FROM: f32 = 0.75;
const COVERED_FROM: f32 = 0.25;
// How far the outline reaches out of the hidden part, in pixels.
const OUTLINE_RADIUS_PX: i32 = 2;
// How much of the hidden part the silhouette's color covers: the shape reads, and what hides it still shows.
const FILL_OPACITY: f32 = 0.35;

// The mask at `pixel`, of a mask of `size` pixels; nothing out of it.
fn mask_at(pixel: vec2<i32>, size: vec2<i32>) -> vec4<f32> {
    if any(pixel < vec2<i32>(0)) || any(pixel >= size) {
        return vec4<f32>(0.0);
    }
    return textureLoad(mask, pixel, 0);
}

// Blended over the frame: the silhouette's fill over the hidden part, its outline around it, nothing elsewhere.
@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(position.xy);
    let size = vec2<i32>(textureDimensions(mask));
    let here = mask_at(pixel, size);
    if here.a >= HIDDEN_FROM {
        return vec4<f32>(here.rgb, FILL_OPACITY);
    }
    if here.a >= COVERED_FROM {
        return vec4<f32>(0.0);
    }
    for (var y = -OUTLINE_RADIUS_PX; y <= OUTLINE_RADIUS_PX; y++) {
        for (var x = -OUTLINE_RADIUS_PX; x <= OUTLINE_RADIUS_PX; x++) {
            let is_within = x * x + y * y <= OUTLINE_RADIUS_PX * OUTLINE_RADIUS_PX;
            let near = mask_at(pixel + vec2<i32>(x, y), size);
            if is_within && near.a >= HIDDEN_FROM {
                return vec4<f32>(near.rgb, 1.0);
            }
        }
    }
    return vec4<f32>(0.0);
}
