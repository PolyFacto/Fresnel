// The picking layers of an editor's scene view (`picking/sprite_layer.rs`, ADR 0066): the sprites drawn again
// without the temporal anti-aliasing's jitter, so that the layers stay still from frame to frame where the picture
// settles. The id layer keeps, at each pixel, the entity whose sprite shows there, as the G-buffer keeps its
// colors: the same coverage, the same depth per pixel, the nearest kept (`fragment_ids_*`). The selection mask
// marks every pixel a selected entity's sprite covers, hidden or not (`fragment_mask_*`). Follows `view.wgsl`,
// `octahedral.wgsl`, `thickness.wgsl` and `sprites.wgsl`.

// The entity of each sprite of the frame's list, in its order: its index in the world, plus one.
@group(2) @binding(0)
var<storage, read> entities: array<u32>;
// The selected entities, by index: bit `index % 32` of word `index / 32`.
@group(2) @binding(1)
var<storage, read> selected: array<u32>;

// Bits of a word of `selected`.
const WORD_BITS: u32 = 32u;

// The corner of a sprite's quad as the id layer draws it: the sprite's `Fragment` (`sprites.wgsl`), without the
// jitter, and its entity.
struct IdVertex {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec3<f32>,
    @location(2) @interpolate(flat) depth_range: vec2<f32>,
    @location(3) @interpolate(flat) emission_nits: f32,
    @location(4) steady_position: vec2<f32>,
    @location(5) previous_position: vec2<f32>,
    @location(6) @interpolate(flat) entity: u32,
}

// What the id layer keeps of a pixel: the entity, and its depth for the depth test.
struct IdPixel {
    @location(0) entity: u32,
    @builtin(frag_depth) depth: f32,
}

@vertex
fn vertex_ids(
    @builtin(vertex_index) corner_index: u32,
    @builtin(instance_index) instance_index: u32,
    sprite: Instance,
) -> IdVertex {
    let fragment = sprite_vertex(corner_index, sprite);
    // The view is orthographic: `w` is 1, and the steady position is the clip position without the jitter.
    return IdVertex(
        vec4<f32>(fragment.steady_position, fragment.clip_position.zw),
        fragment.uv,
        fragment.tint,
        fragment.depth_range,
        fragment.emission_nits,
        fragment.steady_position,
        fragment.previous_position,
        entities[instance_index],
    );
}

// A plain sprite, flat at its anchor's depth.
@fragment
fn fragment_ids_plain(fragment: Fragment, @location(6) @interpolate(flat) entity: u32) -> IdPixel {
    let albedo = textureSample(albedo_texture, sprite_sampler, fragment.uv);
    if albedo.a < COVERAGE_THRESHOLD {
        discard;
    }
    return IdPixel(entity, fragment.clip_position.z);
}

// A packed sprite, each pixel at the depth its depth layers give.
@fragment
fn fragment_ids_packed(fragment: Fragment, @location(6) @interpolate(flat) entity: u32) -> IdPixel {
    let albedo = sample_page(albedo_texture, fragment);
    let place = packed_depth(fragment);
    if albedo.a < COVERAGE_THRESHOLD {
        discard;
    }
    return IdPixel(entity, place.depth);
}

// Whether the entity of id `entity` (its index plus one) is selected.
fn is_selected(entity: u32) -> bool {
    if entity == 0u {
        return false;
    }
    let index = entity - 1u;
    let word = index / WORD_BITS;
    if word >= arrayLength(&selected) {
        return false;
    }
    return ((selected[word] >> (index % WORD_BITS)) & 1u) == 1u;
}

// A plain sprite of a selected entity.
@fragment
fn fragment_mask_plain(fragment: Fragment, @location(6) @interpolate(flat) entity: u32) -> @location(0) u32 {
    let albedo = textureSample(albedo_texture, sprite_sampler, fragment.uv);
    if albedo.a < COVERAGE_THRESHOLD || !is_selected(entity) {
        discard;
    }
    return 1u;
}

// A packed sprite of a selected entity.
@fragment
fn fragment_mask_packed(fragment: Fragment, @location(6) @interpolate(flat) entity: u32) -> @location(0) u32 {
    let albedo = sample_page(albedo_texture, fragment);
    if albedo.a < COVERAGE_THRESHOLD || !is_selected(entity) {
        discard;
    }
    return 1u;
}
