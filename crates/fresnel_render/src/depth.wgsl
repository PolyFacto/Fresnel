// The mapping of the depths of the world into the range of the depth buffer, shared by the
// sprites and the particles, which compare their depths through the same buffer, and by the
// lighting pass and the reflections, which read it back. It is put before the source of their
// shaders (`SPRITE_SHADER` and `PARTICLE_SHADER` in `pass.rs`, `LIGHTING_SHADER` in
// `lighting.rs`, `REFLECTION_SHADER` in `reflections.rs`).

// The distance from the camera, in tiles, brought to a quarter of the range of the depth buffer
// from its middle (`buffer_depth`). Around the camera, the buffer tells apart depths about
// 1e-5 tiles apart, far less than the ties broken by `TIE_DEPTH_TILES` in `batch.rs`.
const DEPTH_SPREAD_TILES: f32 = 64.0;

// Brings a depth, in tiles from the depth of the camera, into the range of the depth buffer: from
// 0 at the back to 1 at the front, the camera in the middle. The depth of the world has no
// bounds: this keeps every sprite and every particle in the buffer, wherever it is, with the
// finest precision around the camera, which the screen shows.
fn buffer_depth(depth: f32) -> f32 {
    let spread = depth / DEPTH_SPREAD_TILES;
    return 0.5 + 0.5 * spread / (1.0 + abs(spread));
}

// The depth, in tiles from the depth of the camera, that `buffer_depth` brought to `value`, a
// value of the depth buffer other than its back, 0, and its front, 1.
fn depth_from_buffer(value: f32) -> f32 {
    let mapped = 2.0 * value - 1.0;
    return DEPTH_SPREAD_TILES * mapped / (1.0 - abs(mapped));
}
