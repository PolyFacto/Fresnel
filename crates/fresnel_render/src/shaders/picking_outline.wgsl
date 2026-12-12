// The outline of what an editor selected (`picking.rs`, ADR 0066), blended over the scene's image: the pixels
// around the selected entities' sprites, read from the entity id layer (`picking_ids.wgsl`). Follows
// `screen_triangle.wgsl`.

// The entity id layer: at each pixel, the index of the entity shown there plus one, 0 where none is.
@group(0) @binding(0)
var ids: texture_2d<u32>;
// The selected entities, by index: bit `index % 32` of word `index / 32`.
@group(0) @binding(1)
var<storage, read> selected: array<u32>;

// How far the outline reaches out of the selected sprites, in pixels.
const OUTLINE_RADIUS_PX: i32 = 2;
// The outline's color, linear, and how much of it covers the scene: an orange that stands out of the night's blues.
const OUTLINE_COLOR: vec4<f32> = vec4<f32>(1.0, 0.36, 0.02, 1.0);
// Bits of a word of `selected`.
const WORD_BITS: u32 = 32u;

// Whether the entity of id layer value `id` is selected.
fn is_selected(id: u32) -> bool {
    if id == 0u {
        return false;
    }
    let index = id - 1u;
    let word = index / WORD_BITS;
    if word >= arrayLength(&selected) {
        return false;
    }
    return ((selected[word] >> (index % WORD_BITS)) & 1u) == 1u;
}

// Whether the pixel at `pixel` of the id layer, of `size` pixels, shows a selected entity; pixels out of it show
// none.
fn shows_selected(pixel: vec2<i32>, size: vec2<i32>) -> bool {
    if any(pixel < vec2<i32>(0)) || any(pixel >= size) {
        return false;
    }
    return is_selected(textureLoad(ids, pixel, 0).r);
}

// Blended over the scene's image: the outline's color around the selected sprites, nothing elsewhere.
@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(position.xy);
    let size = vec2<i32>(textureDimensions(ids));
    if shows_selected(pixel, size) {
        return vec4<f32>(0.0);
    }
    for (var y = -OUTLINE_RADIUS_PX; y <= OUTLINE_RADIUS_PX; y++) {
        for (var x = -OUTLINE_RADIUS_PX; x <= OUTLINE_RADIUS_PX; x++) {
            let is_within = x * x + y * y <= OUTLINE_RADIUS_PX * OUTLINE_RADIUS_PX;
            if is_within && shows_selected(pixel + vec2<i32>(x, y), size) {
                return OUTLINE_COLOR;
            }
        }
    }
    return vec4<f32>(0.0);
}
