// The outline of what an editor selected (`picking.rs`, ADR 0066), blended over the scene's image: the pixels
// around the selection mask, every pixel the selected entities' sprites cover (`picking_ids.wgsl`). Follows
// `screen_triangle.wgsl`.

// The selection mask: 1 where a selected entity's sprite covers the pixel, 0 elsewhere.
@group(0) @binding(0)
var mask: texture_2d<u32>;

// How far the outline reaches out of the selected sprites, in pixels.
const OUTLINE_RADIUS_PX: i32 = 2;
// The outline's color, linear, and how much of it covers the scene: an orange that stands out of the night's blues.
const OUTLINE_COLOR: vec4<f32> = vec4<f32>(1.0, 0.36, 0.02, 1.0);

// Whether the pixel at `pixel` of the mask, of `size` pixels, is selected; pixels out of it are not.
fn is_selected(pixel: vec2<i32>, size: vec2<i32>) -> bool {
    if any(pixel < vec2<i32>(0)) || any(pixel >= size) {
        return false;
    }
    return textureLoad(mask, pixel, 0).r != 0u;
}

// Blended over the scene's image: the outline's color around the selected sprites, nothing elsewhere.
@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(position.xy);
    let size = vec2<i32>(textureDimensions(mask));
    if is_selected(pixel, size) {
        return vec4<f32>(0.0);
    }
    for (var y = -OUTLINE_RADIUS_PX; y <= OUTLINE_RADIUS_PX; y++) {
        for (var x = -OUTLINE_RADIUS_PX; x <= OUTLINE_RADIUS_PX; x++) {
            let is_within = x * x + y * y <= OUTLINE_RADIUS_PX * OUTLINE_RADIUS_PX;
            if is_within && is_selected(pixel + vec2<i32>(x, y), size) {
                return OUTLINE_COLOR;
            }
        }
    }
    return vec4<f32>(0.0);
}
