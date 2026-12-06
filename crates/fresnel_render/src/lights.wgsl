// The dynamic lights of the frame (`lights.rs`), which light the opaque pixels in the lighting
// pass (`lighting.wgsl`) and the semi-transparent pixels of the sprites (`sprite.wgsl`) alike.
// It is put after the PBR model, `pbr.wgsl`, in the source of both shaders.
//
// The target is cut into square tiles of `LIGHT_TILE_PX` pixels. Each tile has the list of the
// point lights and the spots that may reach it: a pixel goes through those of its tile, and
// through every directional light.
//
// A pixel is lit at its point in the space of the camera, in tiles, found from its position on
// the target and its depth.

// The frame: `LightFrameUniform` in `lights.rs`.
struct LightFrame {
    // Turns the target pixel of a point, from `camera_px`, and its depth, in tiles from the depth
    // of the camera, into its position in the space of the camera, in tiles.
    from_pixel: mat3x3<f32>,
    // The target pixel of the camera.
    camera_px: vec2<f32>,
    // How many tiles the target is cut into, across and down.
    tiles: vec2<u32>,
    // How many directional lights come first among the lights.
    directional_count: u32,
}

// A light: `GpuLight` in `lights.rs`.
struct Light {
    // The position it shines from, in the space of the camera, in tiles from the camera.
    position: vec3<f32>,
    // How far it shines, in tiles.
    reach: f32,
    // Its linear colour times its intensity.
    color: vec3<f32>,
    // What its cone lets through, from the cosine of the angle of a direction from its axis:
    // the cosine times `cone_scale`, plus `cone_offset`. 0 and 1 for a point light.
    cone_scale: f32,
    // The direction it shines towards, in the space of the camera, of length 1.
    direction: vec3<f32>,
    cone_offset: f32,
}

@group(0) @binding(5) var<uniform> light_frame: LightFrame;
@group(0) @binding(6) var<storage, read> lights: array<Light>;
// For each tile, row by row, where its list starts among `light_indices`, and its length.
@group(0) @binding(7) var<storage, read> light_tiles: array<vec2<u32>>;
@group(0) @binding(8) var<storage, read> light_indices: array<u32>;

// The side of the tiles, in pixels: `LIGHT_TILE_PX` in `lights.rs`.
const LIGHT_TILE_PX: f32 = 32.0;
// The distance below which a point light or a spot no longer grows brighter, in tiles: the
// light of a single point would otherwise be infinite on it.
const MIN_LIGHT_DISTANCE: f32 = 0.25;
// The distance below which a pixel is at the very point of a light, which then lights it from no
// direction.
const SAME_POINT: f32 = 1.0e-6;

// How much of its light a point light or a spot of `reach` gives at `distance`: the inverse of
// the square of the distance, 1 at one tile, brought smoothly to 0 at its reach, as in Unreal
// and glTF.
fn falloff(distance: f32, reach: f32) -> f32 {
    let ratio = distance / reach;
    let ratio2 = ratio * ratio;
    let window = saturate(1.0 - ratio2 * ratio2);
    let near = max(distance, MIN_LIGHT_DISTANCE);
    return window * window / (near * near);
}

// The light the dynamic lights give to the pixel at the target position `pixel`, of `depth`, in
// tiles from the depth of the camera, of `albedo`, `normal` and `orm`, as in `ambient_light`.
fn dynamic_light(
    pixel: vec2<f32>,
    depth: f32,
    albedo: vec3<f32>,
    normal: vec3<f32>,
    orm: vec3<f32>,
) -> vec3<f32> {
    var light = vec3<f32>(0.0);
    for (var i = 0u; i < light_frame.directional_count; i++) {
        let directional = lights[i];
        light += direct_light(albedo, normal, orm, -directional.direction, directional.color);
    }
    let point = light_frame.from_pixel * vec3<f32>(pixel - light_frame.camera_px, depth);
    let tile = min(vec2<u32>(max(pixel, vec2<f32>(0.0)) / LIGHT_TILE_PX), light_frame.tiles - 1u);
    let list = light_tiles[tile.y * light_frame.tiles.x + tile.x];
    for (var i = 0u; i < list.y; i++) {
        let local = lights[light_indices[list.x + i]];
        let to_light = local.position - point;
        let distance = length(to_light);
        if distance >= local.reach {
            continue;
        }
        let direction = to_light / max(distance, SAME_POINT);
        let along = dot(local.direction, -direction);
        let cone = saturate(along * local.cone_scale + local.cone_offset);
        let radiance = local.color * (falloff(distance, local.reach) * cone * cone);
        light += direct_light(albedo, normal, orm, direction, radiance);
    }
    return light;
}
