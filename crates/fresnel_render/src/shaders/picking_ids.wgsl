// The entity id layer of an editor's scene view (`picking.rs`, ADR 0066): the sprites drawn again, each pixel
// keeping the entity whose sprite shows there, as the G-buffer keeps its colors: the same coverage, the same depth
// per pixel, the nearest kept. Drawn without the temporal anti-aliasing's jitter: the ids stay still from frame to
// frame, where the picture settles. Follows `view.wgsl`, `octahedral.wgsl`, `thickness.wgsl` and `sprites.wgsl`.

// The entity of each sprite of the frame's list, in its order: its index in the world, plus one.
@group(2) @binding(0)
var<storage, read> entities: array<u32>;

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
