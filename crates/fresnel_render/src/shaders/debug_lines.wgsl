// Debug lines (docs/architecture/rendering.md): segments of the world, flat colored, over the frame.

// The camera, shared by every pass that draws the world (`view_uniform.rs`).
struct View {
    // World to clip space.
    view_projection: mat4x4<f32>,
}

@group(0) @binding(0)
var<uniform> view: View;

// An end of a segment (`LineVertex` in `debug_lines.rs`).
struct Vertex {
    // In the world, meters.
    @location(0) position: vec3<f32>,
    // Linear.
    @location(1) color: vec3<f32>,
}

struct Fragment {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec3<f32>,
}

@vertex
fn vertex_main(vertex: Vertex) -> Fragment {
    var fragment: Fragment;
    fragment.clip_position = view.view_projection * vec4<f32>(vertex.position, 1.0);
    fragment.color = vertex.color;
    return fragment;
}

@fragment
fn fragment_main(fragment: Fragment) -> @location(0) vec4<f32> {
    return vec4<f32>(fragment.color, 1.0);
}
