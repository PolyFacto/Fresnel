// The camera (`view_uniform.rs`), shared by every pass that draws the world: the renderer puts this file in
// front of their shaders.
struct View {
    // World to clip space.
    view_projection: mat4x4<f32>,
    // Clip space to world.
    inverse_view_projection: mat4x4<f32>,
    // Right on the screen, a unit direction of the world (`w` unused).
    right: vec4<f32>,
    // Up the screen, a unit direction of the world (`w` unused).
    up: vec4<f32>,
    // Into the screen, where the camera looks, a unit direction of the world; `w`: how much the clip space's
    // depth grows per meter along it.
    forward: vec4<f32>,
}

@group(0) @binding(0)
var<uniform> view: View;
