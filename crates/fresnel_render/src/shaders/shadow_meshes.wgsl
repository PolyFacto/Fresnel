// The shadows of the meshes (`shadow_maps.rs`, ADR 0061): how much of a channel's light reaches a point, from the
// shadow map its light's casters were drawn into. Read by the march (`shadow_march.wgsl`) before it marches through
// what the screen shows. Follows `shadow_settings.wgsl`.

// `GpuMapSettings` in `shadow_maps.rs`.
struct MeshShadows {
    // World to the directional light's map, in clip space.
    sun_from_world: mat4x4<f32>,
    // World to each face of each channel's cube, in clip space: channel `c`'s face `f` at `c * CUBE_FACES + f`.
    faces_from_world: array<mat4x4<f32>, 24>,
    // Per channel: `SUN` or `POINT` where its map was drawn, `NO_LIGHT` where none was (no light, or no caster).
    kinds: vec4<u32>,
}

@group(3) @binding(0)
var<uniform> mesh_shadows: MeshShadows;
@group(3) @binding(1)
var sun_map: texture_depth_2d;
@group(3) @binding(2)
var point_maps: texture_depth_2d_array;
// Compares a depth with the four nearest texels of a map: the share of them it lies at or before.
@group(3) @binding(3)
var map_sampler: sampler_comparison;

// Faces of a point light's cube, in `shadow_maps.rs`'s order: +X, -X, +Y, -Y, +Z, -Z.
const CUBE_FACES: u32 = 6u;
// Meters a point is moved towards the light before its map is read, besides along its normal: what the sprite's
// depth holds of its surface lies within this of the mesh's (the depth's own roughness).
const MESH_SHADOW_BIAS_M: f32 = SHADOW_DEPTH_BIAS_M;

// Where `world` falls in the map of `map_from_world`: its texture coordinates in `xy`, its depth in `z`.
fn map_point(map_from_world: mat4x4<f32>, world: vec3<f32>) -> vec3<f32> {
    let clip = map_from_world * vec4<f32>(world, 1.0);
    let device = clip.xyz / clip.w;
    return vec3<f32>(device.x * 0.5 + 0.5, 0.5 - device.y * 0.5, device.z);
}

// The face of a cube seeing `direction` from its center.
fn cube_face(direction: vec3<f32>) -> u32 {
    let along = abs(direction);
    if along.x >= along.y && along.x >= along.z {
        return select(1u, 0u, direction.x > 0.0);
    }
    if along.y >= along.z {
        return select(3u, 2u, direction.y > 0.0);
    }
    return select(5u, 4u, direction.z > 0.0);
}

// How much of the light of `channel` reaches the point `at`, read from its map, moved off its surface along
// `normal` and towards the light along `to_light`, a unit direction: 0 in shadow, 1 lit; 1 for a channel without a
// map, and outside the directional light's.
fn mesh_visibility(channel: u32, at: vec3<f32>, normal: vec3<f32>, to_light: vec3<f32>) -> f32 {
    let kind = mesh_shadows.kinds[channel];
    if kind == NO_LIGHT {
        return 1.0;
    }
    let moved = at + normal * SHADOW_NORMAL_OFFSET_M + to_light * MESH_SHADOW_BIAS_M;
    if kind == SUN {
        let seen = map_point(mesh_shadows.sun_from_world, moved);
        if any(seen.xy < vec2<f32>(0.0)) || any(seen.xy > vec2<f32>(1.0)) {
            return 1.0;
        }
        // Farther than every caster: behind whatever the map saw there.
        return textureSampleCompareLevel(sun_map, map_sampler, seen.xy, min(seen.z, 1.0));
    }
    let light = shadow.lights[channel].xyz;
    let layer = channel * CUBE_FACES + cube_face(moved - light);
    let seen = map_point(mesh_shadows.faces_from_world[layer], moved);
    return textureSampleCompareLevel(point_maps, map_sampler, seen.xy, layer, clamp(seen.z, 0.0, 1.0));
}
