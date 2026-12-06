// The vertex shaders of the passes that cover the whole target with one triangle, such as the
// lighting, the reflections, the bloom and the tonemapping. It is put before their source
// (`LIGHTING_SHADER` in `lighting.rs`, `REFLECTION_SHADER` in `reflections.rs`, `BLOOM_SHADER` in
// `bloom.rs` and `TONEMAP_SHADER` in `hdr.rs`), which draw 3 vertices.

// The corner of the triangle of the vertex `index`: (0, 0), (2, 0) and (0, 2), for the vertices
// 0, 1 and 2.
fn fullscreen_corner(index: u32) -> vec2<f32> {
    return vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
}

// A triangle that covers the whole target: its corners are (-1, -1), (3, -1) and (-1, 3) in
// clip space.
@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(fullscreen_corner(index) * 2.0 - 1.0, 0.0, 1.0);
}

// A point of the triangle that covers the target, with its texture coordinates: (0, 0) at the
// top left corner of the target, (1, 1) at the bottom right one.
struct Covered {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

// The same triangle, with the texture coordinates of each point.
@vertex
fn vertex_uv(@builtin(vertex_index) index: u32) -> Covered {
    let corner = fullscreen_corner(index);
    return Covered(vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0), vec2<f32>(corner.x, 1.0 - corner.y));
}
