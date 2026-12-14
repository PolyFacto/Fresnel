// The shadows of the meshes (`shadow_maps.rs`, ADR 0061, ADR 0083): how much of a slot's light reaches a point, from
// the shadow maps its light's casters were drawn into. Read by the march (`shadow_march.wgsl`) before it marches
// through what the screen shows, and by the volumetric fog. Follows `shadow_settings.wgsl`.

// `GpuMapSettings` in `shadow_maps.rs`.
struct MeshShadows {
    // World to the directional light's map, in clip space.
    sun_from_world: mat4x4<f32>,
    // World to each face of each slot's cube, in clip space; a frustum's in the first.
    faces_from_world: array<array<mat4x4<f32>, 6>, 32>,
    // Per slot: in `x`, `SUN`, `POINT` (a cube) or `FRUSTUM` where its maps were drawn, `NO_LIGHT` where none were
    // (no light, or no caster); in `y`, the layer of `point_maps` its first face lies in.
    maps: array<vec4<u32>, 32>,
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
// A slot's map is one frustum, a spot's over its cone, in one layer (`MapKind` in `shadow_maps.rs`).
const FRUSTUM: u32 = 3u;
// Meters a point is moved off its surface along its normal before a light is looked for, by the march and here: what
// the depth of a sprite's own pixels holds of its relief (2 × 2 rendered pixels averaged, a joint between flags) does
// not shadow it.
const SHADOW_NORMAL_OFFSET_M: f32 = 0.03;
// Meters a point is moved towards the light before its map is read, besides along its normal: what the sprite's
// depth holds of its surface lies within this of the mesh's (the depth's own roughness).
const MESH_SHADOW_BIAS_M: f32 = SHADOW_DEPTH_BIAS_M;

// Where `world` falls in the map of `map_from_world`: its texture coordinates in `xy`, its depth in `z`; `w` the
// clip space's, negative behind a perspective's eye.
fn map_point(map_from_world: mat4x4<f32>, world: vec3<f32>) -> vec4<f32> {
    let clip = map_from_world * vec4<f32>(world, 1.0);
    let device = clip.xyz / clip.w;
    return vec4<f32>(device.x * 0.5 + 0.5, 0.5 - device.y * 0.5, device.z, clip.w);
}

// Whether `seen`, from `map_point`, falls within its map, before its eye.
fn is_in_map(seen: vec4<f32>) -> bool {
    return seen.w > 0.0 && all(seen.xy >= vec2<f32>(0.0)) && all(seen.xy <= vec2<f32>(1.0));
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

// How much of the light of `slot` reaches the point `at`, read from its map, moved off its surface along `normal`
// and towards the light along `to_light`, a unit direction: 0 in shadow, 1 lit; 1 for a slot without a map, and
// outside the directional light's or a spot's (which lights nothing there).
fn mesh_visibility(slot: u32, at: vec3<f32>, normal: vec3<f32>, to_light: vec3<f32>) -> f32 {
    let map = mesh_shadows.maps[slot];
    let kind = map.x;
    if kind == NO_LIGHT {
        return 1.0;
    }
    let moved = at + normal * SHADOW_NORMAL_OFFSET_M + to_light * MESH_SHADOW_BIAS_M;
    if kind == SUN {
        let seen = map_point(mesh_shadows.sun_from_world, moved);
        if !is_in_map(seen) {
            return 1.0;
        }
        // Farther than every caster: behind whatever the map saw there.
        return textureSampleCompareLevel(sun_map, map_sampler, seen.xy, min(seen.z, 1.0));
    }
    var face = 0u;
    if kind != FRUSTUM {
        face = cube_face(moved - shadow.slots[slot].caster.xyz);
    }
    let seen = map_point(mesh_shadows.faces_from_world[slot][face], moved);
    if kind == FRUSTUM && !is_in_map(seen) {
        return 1.0;
    }
    let layer = map.y + face;
    return textureSampleCompareLevel(point_maps, map_sampler, seen.xy, layer, clamp(seen.z, 0.0, 1.0));
}
