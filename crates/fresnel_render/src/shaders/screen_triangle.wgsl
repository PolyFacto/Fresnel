// One triangle covering the screen (`screen_pass.rs`): the vertex shader of the passes that compute each pixel of
// the frame from the G-buffer.

@vertex
fn vertex_main(@builtin(vertex_index) corner: u32) -> @builtin(position) vec4<f32> {
    // Corners (-1, -1), (3, -1), (-1, 3): the screen and beyond, clipped.
    let uv = vec2<f32>(f32((corner << 1u) & 2u), f32(corner & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}
