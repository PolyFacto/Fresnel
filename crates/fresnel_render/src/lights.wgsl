// The dynamic lights of the frame (`lights.rs`), which light the opaque pixels in the lighting
// pass (`lighting.wgsl`) and the semi-transparent pixels of the sprites (`sprite.wgsl`) alike.
// It is put after the rays through the depth buffer, `ray.wgsl`, and the PBR model, `pbr.wgsl`,
// in the source of both shaders.
//
// The target is cut into square tiles of `LIGHT_TILE_PX` pixels. Each tile has the list of the
// point lights and the spots that may reach it: a pixel goes through those of its tile, and
// through every directional light.
//
// A pixel is lit at its point in the space of the camera, in tiles, found from its position on
// the target and its depth.
//
// The shadows are cast in screen space: from the pixel, a ray steps towards the light through
// the depth buffer (`shadow`). Where it passes behind a surface of the depth buffer, something
// closer to the light hides the pixel from it. Only the opaque pixels on the screen cast shadows:
// the depth buffer holds nothing else.

// The frame: `LightFrameUniform` in `lights.rs`.
struct LightFrame {
    // Turns the target pixel of a point, from `camera_px`, and its depth, in tiles from the depth
    // of the camera, into its position in the space of the camera, in tiles.
    from_pixel: mat3x3<f32>,
    // Turns a direction of the space of the camera, in tiles, into the pixels across and down the
    // target, and the depth, in tiles, it moves by: the inverse of `from_pixel`.
    to_pixel: mat3x3<f32>,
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
    // 1 if it casts shadows, 0 otherwise.
    shadows: u32,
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

// How far the ray of a shadow goes at most, in tiles: the shadow of something stops this far from
// it. Nearer, the ray of a point light or a spot stops at the light.
const SHADOW_RAY_TILES: f32 = 4.0;
// How many steps the ray of a shadow takes. They are closer together near the pixel, where the
// shadows of what touches it are sharp, and further apart towards the end of the ray.
const SHADOW_STEPS: u32 = 24u;
// How thick a surface of the depth buffer is taken to be, behind its front, in tiles: a ray that
// passes further behind it goes behind the object, which does not hide the light.
const SHADOW_THICKNESS_TILES: f32 = 1.0;
// The last part of the thickness over which what a surface hides fades out, so that the shadow
// of an object does not end at a hard edge where the ray passes behind it.
const SHADOW_THICKNESS_FADE: f32 = 0.5;
// How far behind a surface a ray must go to be hidden by it, in tiles: the depths of a surface,
// rounded by its depth map and the depth buffer, would otherwise hide it from itself.
const SHADOW_BIAS_TILES: f32 = 0.02;
// How far along its normal the ray of a pixel starts, in tiles: a surface lit at a grazing angle
// would otherwise shadow itself.
const SHADOW_NORMAL_OFFSET_TILES: f32 = 0.05;
// How much further behind a surface a ray must go to be hidden by it fully, per tile along the
// ray: the shadow of the edge of an object softens as it lies further from it, as a penumbra.
const SHADOW_PENUMBRA: f32 = 0.2;
// The last part of the length of the ray over which the shadows fade out, so that they do not
// stop at a hard edge.
const SHADOW_FADE: f32 = 0.25;
// How far from a point light or a spot nothing hides it, in tiles: the lamp that holds a light
// does not shadow everything around it.
const LIGHT_CLEARANCE_TILES: f32 = 0.5;

// How much of the light from `to_light`, a direction of the space of the camera of length 1,
// reaches the point at `start`, the target position of a pixel and its depth, of `normal`: 1
// where nothing hides it, 0 in shadow. The ray goes `tiles` towards the light, or less where it
// leaves the target. Its steps are moved back by part of a step, which changes from one pixel to
// the next.
fn shadow(start: vec3<f32>, normal: vec3<f32>, to_light: vec3<f32>, tiles: f32) -> f32 {
    if tiles <= 0.0 {
        return 1.0;
    }
    let jitter = interleaved_noise(start.xy);
    let origin = start + light_frame.to_pixel * (normal * SHADOW_NORMAL_OFFSET_TILES);
    let direction = light_frame.to_pixel * to_light;
    let reach = ray_length(origin.xy, direction.xy, tiles);
    let fade_from = 1.0 - SHADOW_FADE;
    let thick_from = SHADOW_THICKNESS_TILES * (1.0 - SHADOW_THICKNESS_FADE);
    var hidden = 0.0;
    for (var i = 1u; i <= SHADOW_STEPS; i++) {
        let progress = (f32(i) - jitter) / f32(SHADOW_STEPS);
        let along = pow(progress, 1.5) * tiles;
        if along > reach {
            break;
        }
        let depth = behind(origin + direction * along);
        let entered = saturate(
            (depth - SHADOW_BIAS_TILES) / (SHADOW_BIAS_TILES + SHADOW_PENUMBRA * along),
        );
        let inside = 1.0 - smoothstep(thick_from, SHADOW_THICKNESS_TILES, depth);
        let near = 1.0 - smoothstep(fade_from, 1.0, along / tiles);
        hidden = max(hidden, entered * inside * near);
        if hidden >= 1.0 {
            break;
        }
    }
    return 1.0 - hidden;
}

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
    let start = vec3<f32>(pixel, depth);
    for (var i = 0u; i < light_frame.directional_count; i++) {
        let directional = lights[i];
        let to_light = -directional.direction;
        var radiance = directional.color;
        if directional.shadows != 0u && dot(normal, to_light) > 0.0 {
            radiance *= shadow(start, normal, to_light, SHADOW_RAY_TILES);
        }
        light += direct_light(albedo, normal, orm, to_light, radiance);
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
        // No ray where the light gives nothing.
        if cone <= 0.0 || dot(normal, direction) <= 0.0 {
            continue;
        }
        var radiance = local.color * (falloff(distance, local.reach) * cone * cone);
        if local.shadows != 0u {
            let tiles = min(SHADOW_RAY_TILES, distance - LIGHT_CLEARANCE_TILES);
            radiance *= shadow(start, normal, direction, tiles);
        }
        light += direct_light(albedo, normal, orm, direction, radiance);
    }
    return light;
}
