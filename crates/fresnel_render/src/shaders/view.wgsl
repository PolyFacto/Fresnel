// The camera (`view_uniform.rs`), shared by every pass that draws the world: the renderer puts this file in
// front of their shaders.
struct View {
    // World to clip space, moved within a pixel by the temporal anti-aliasing's jitter.
    view_projection: mat4x4<f32>,
    // Clip space to world, the jitter included.
    inverse_view_projection: mat4x4<f32>,
    // World to clip space at the previous frame, without its jitter.
    previous_view_projection: mat4x4<f32>,
    // Right on the screen, a unit direction of the world (`w` unused).
    right: vec4<f32>,
    // Up the screen, a unit direction of the world (`w` unused).
    up: vec4<f32>,
    // Into the screen, where the camera looks, a unit direction of the world; `w`: how much the clip space's
    // depth grows per meter along it.
    forward: vec4<f32>,
    // `x`: the bias of the mipmap level the pages of packed sprites are read at (`MipmapBias`); `yzw` unused.
    sprite_sampling: vec4<f32>,
    // `xy`: what the jitter moves the clip space by (zero without the temporal anti-aliasing); `zw` unused.
    jitter: vec4<f32>,
}

@group(0) @binding(0)
var<uniform> view: View;

// Where `world` shows in clip space, without the jitter: still from frame to frame when nothing moves.
fn steady_clip_position(world: vec3<f32>) -> vec4<f32> {
    let clip = view.view_projection * vec4<f32>(world, 1.0);
    return vec4<f32>(clip.xy - view.jitter.xy * clip.w, clip.zw);
}

// Where the point at `position` of a screen of `size` pixels (from its top-left corner: a pixel's center is at
// half a pixel), of depth `depth` in the depth buffer, stands in the world.
fn world_position(position: vec2<f32>, size: vec2<f32>, depth: f32) -> vec3<f32> {
    let clip = vec2<f32>(position.x / size.x * 2.0 - 1.0, 1.0 - position.y / size.y * 2.0);
    let world = view.inverse_view_projection * vec4<f32>(clip, depth, 1.0);
    return world.xyz / world.w;
}
