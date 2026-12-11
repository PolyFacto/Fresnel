// The shadow maps (`shadow_maps.rs`, ADR 0061): the triangles of the meshes casting shadows, in world space, drawn
// from a light into its map, depth only.

// World to the map's clip space: the directional light's map, or a face of a point light's cube.
@group(0) @binding(0)
var<uniform> map_from_world: mat4x4<f32>;

@vertex
fn vertex_main(@location(0) corner: vec3<f32>) -> @builtin(position) vec4<f32> {
    return map_from_world * vec4<f32>(corner, 1.0);
}
