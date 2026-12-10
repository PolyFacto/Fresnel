// Shadows found in screen space (`shadows.rs`): from a pixel, a way towards a light, drawn across the screen,
// reading the depth of what the camera sees at steps along it; the pixel is in shadow when what shows at a step
// stands in front of the way, no more than its thickness: the sprite's own, else the assumed one. Follows
// `view.wgsl`, `gbuffer.wgsl`, `dither.wgsl` (its hash), `light_tiles.wgsl` and `thickness.wgsl`.

// Meters the way starts off the surface, along its normal: what the depth of a sprite's own pixels holds of its
// relief (2 × 2 rendered pixels averaged, a joint between flags) does not shadow it.
const SHADOW_NORMAL_OFFSET_M: f32 = 0.03;
// Meters something must stand in front of the way to hide it: the depth's own roughness, from pixel to pixel,
// hides nothing.
const SHADOW_DEPTH_BIAS_M: f32 = 0.03;
// Meters before a point light the way stops: what glows around the light (a brazier's flames) does not hide it.
const SHADOW_LIGHT_CLEARANCE_M: f32 = 0.3;

// Where `world` shows on a screen of `size` pixels: pixels from its top-left corner in `xy`, the depth buffer's
// value in `z`. The inverse of `world_position`.
fn screen_point(world: vec3<f32>, size: vec2<f32>) -> vec3<f32> {
    let clip = view.view_projection * vec4<f32>(world, 1.0);
    let device = clip.xyz / clip.w;
    return vec3<f32>((device.x * 0.5 + 0.5) * size.x, (0.5 - device.y * 0.5) * size.y, device.z);
}

// The noise of `pixel` this frame, from 0 to 1: where along each of its steps the way reads the depth, so that
// thin casters a step would skip show as grain, which the temporal anti-aliasing averages, instead of bands.
fn shadow_noise(pixel: vec2<i32>) -> f32 {
    return fract(unit_noise(pcg(u32(pixel.x) + pcg(u32(pixel.y)))) + lighting.shadows.z);
}

// How much of a light from `to_light`, a unit direction, reaches the surface at `at`, of `normal`, on a screen of
// `size` pixels: 0 in shadow, 1 lit. The way looks `reach_m` meters towards the light.
fn light_visibility(
    at: vec3<f32>,
    normal: vec3<f32>,
    to_light: vec3<f32>,
    reach_m: f32,
    size: vec2<f32>,
    noise: f32,
) -> f32 {
    let steps = lighting.shadow_steps;
    if steps == 0u || reach_m <= 0.0 {
        return 1.0;
    }
    let start = at + normal * SHADOW_NORMAL_OFFSET_M;
    let near = screen_point(start, size);
    let far = screen_point(start + to_light * reach_m, size);
    let depth_per_meter = view.forward.w;
    let bias = SHADOW_DEPTH_BIAS_M * depth_per_meter;
    for (var step = 0u; step < steps; step += 1u) {
        let along = mix(near, far, (f32(step) + noise) / f32(steps));
        if any(along.xy < vec2<f32>(0.0)) || any(along.xy >= size) {
            // Out of the screen: nothing more the camera sees can hide the light.
            break;
        }
        let pixel = vec2<i32>(along.xy);
        let in_front = along.z - load_depth(pixel);
        let thickness = decode_thickness(load_thickness(pixel), lighting.shadows.x) * depth_per_meter;
        if in_front > bias && in_front < thickness {
            return 0.0;
        }
    }
    return 1.0;
}

// How much of the directional light reaches the surface at `at`, of `normal`.
fn sun_visibility(at: vec3<f32>, normal: vec3<f32>, size: vec2<f32>, noise: f32) -> f32 {
    return light_visibility(at, normal, lighting.sun_direction.xyz, lighting.shadows.y, size, noise);
}

// How much of `light` reaches the surface at `at`, of `normal`: all of it from lights that cast no shadow.
fn point_light_visibility(
    light: PointLight,
    at: vec3<f32>,
    normal: vec3<f32>,
    size: vec2<f32>,
    noise: f32,
) -> f32 {
    if light.casts_shadows == 0u {
        return 1.0;
    }
    let to_light = light.position - at;
    let distance = length(to_light);
    return light_visibility(
        at,
        normal,
        to_light / max(distance, SHADOW_LIGHT_CLEARANCE_M),
        distance - SHADOW_LIGHT_CLEARANCE_M,
        size,
        noise,
    );
}
