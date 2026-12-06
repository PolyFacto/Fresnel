// The vertex shader of the passes that cover the whole target with one triangle, such as the
// lighting and the tonemapping. It is put before their source (`LIGHTING_SHADER` in
// `lighting.rs` and `TONEMAP_SHADER` in `hdr.rs`), which draw 3 vertices.

// A triangle that covers the whole target: its corners are (-1, -1), (3, -1) and (-1, 3) in
// clip space, for the vertices 0, 1 and 2.
@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
}
