// The shadows found (`shadow_pass.rs`, ADR 0052, ADR 0053, ADR 0061): from each pixel of the shadows, first the
// shadow map of each light of a channel, which the meshes casting shadows were drawn into (`shadow_meshes.wgsl`);
// then, where they leave it lit, a way towards the light, drawn across the screen, reading at steps along it the
// front and the back of what the screen shows there (`shadow_depth.wgsl`), and of the nearest surface it hides
// (`shadow_hidden.wgsl`); the pixel is in shadow when a step lies inside either: behind its front, before its back.
// What a mesh casts has no thickness on the screen: each surface casts its shadow one way only. Steps crowd near
// the pixel, where contact shadows need them, and spread towards the light; a noise of the pixel and the frame
// moves them along the way, which the history then averages. Into the raw visibility of each channel: 0 in shadow,
// 1 lit. Follows `view.wgsl`, `octahedral.wgsl`, `screen_triangle.wgsl`, `gbuffer.wgsl`, `shadow_settings.wgsl`,
// `shadow_group.wgsl` and `shadow_meshes.wgsl`.

// The front and the back of what the screen shows, at the shadows' resolution (`shadow_depth.wgsl`).
@group(2) @binding(1)
var depths: texture_2d<f32>;
// The normal and the motion of each pixel of the shadows (`shadow_depth.wgsl`).
@group(2) @binding(2)
var guide: texture_2d<f32>;
// The front and the back of the nearest surface behind what the screen shows (`shadow_hidden.wgsl`).
@group(2) @binding(3)
var hidden: texture_2d<f32>;

// Meters the way starts off the surface, along its normal: what the depth of a sprite's own pixels holds of its
// relief (2 × 2 rendered pixels averaged, a joint between flags) does not shadow it.
const SHADOW_NORMAL_OFFSET_M: f32 = 0.03;
// Meters before a point light the way stops: what glows around the light (a brazier's flames) does not hide it.
const SHADOW_LIGHT_CLEARANCE_M: f32 = 0.3;
// How the steps spread along a way towards the directional light: the `n`-th of `N` at
// `(n / N)^STEP_SPACING_POWER` of it, crowded near the pixel, where contact shadows need them.
const STEP_SPACING_POWER: f32 = 2.0;

// Interleaved gradient noise (Jimenez, "Next Generation Post Processing in Call of Duty: Advanced Warfare", 2014):
// neighboring pixels take values far apart, in a pattern whose small blurs average out; moved each frame by a
// step that walks it over every value before repeating.
const NOISE_PIXEL_WEIGHTS: vec2<f32> = vec2<f32>(0.06711056, 0.00583715);
const NOISE_SCALE: f32 = 52.9829189;
const NOISE_FRAME_STEP: f32 = 5.588238;
// Frames before the noise's pattern repeats.
const NOISE_PERIOD: u32 = 64u;

// The noise of the pixel of the shadows at `position` this frame, from 0 to 1.
fn shadow_noise(position: vec2<f32>) -> f32 {
    let moved = position + NOISE_FRAME_STEP * f32(shadow.frame % NOISE_PERIOD);
    return fract(NOISE_SCALE * fract(dot(moved, NOISE_PIXEL_WEIGHTS)));
}

// Where `world` shows on a screen of `size` pixels: pixels from its top-left corner in `xy`, the depth buffer's
// value in `z`. The inverse of `world_position`.
fn screen_point(world: vec3<f32>, size: vec2<f32>) -> vec3<f32> {
    let clip = view.view_projection * vec4<f32>(world, 1.0);
    let device = clip.xyz / clip.w;
    return vec3<f32>((device.x * 0.5 + 0.5) * size.x, (0.5 - device.y * 0.5) * size.y, device.z);
}

// Whether `depth`, a depth buffer value, lies inside a surface of `front_back`: behind its front by more than
// `bias`, before its back.
fn is_inside(depth: f32, front_back: vec2<f32>, bias: f32) -> bool {
    return depth > front_back.x + bias && depth < front_back.y;
}

// Where the step at `share` of the steps (from 0 to 1) stands along the way, as a share of it. Towards the
// directional light, crowded near the pixel. Towards a point light, crowded at both ends: what holds a light (a
// brazier's bowl, a lantern's frame) stands near it and shadows a wide cone, which steps spread evenly there would
// miss in turns, frame after frame, leaving a mottled shadow.
fn step_place(share: f32, ends_at_light: bool) -> f32 {
    if ends_at_light {
        return smoothstep(0.0, 1.0, share);
    }
    return pow(share, STEP_SPACING_POWER);
}

// How much of a light from `to_light`, a unit direction, reaches the surface at `at`, of `normal`, on a screen of
// `size` pixels: 0 in shadow, 1 lit. The way looks `reach_m` meters towards the light, and `ends_at_light` when
// that is a point light's position.
fn light_visibility(
    at: vec3<f32>,
    normal: vec3<f32>,
    to_light: vec3<f32>,
    reach_m: f32,
    ends_at_light: bool,
    size: vec2<f32>,
    noise: f32,
) -> f32 {
    if dot(normal, to_light) <= 0.0 {
        // The surface faces away from the light: in its own shadow. The lighting lights none of it anyway, but the
        // floor next to it reads it where a pixel of the shadows covers both (`shadow_mask.wgsl`): lit, it would
        // show a lit rim around the foot of a prop standing in shadow.
        return 0.0;
    }
    if reach_m <= 0.0 {
        return 1.0;
    }
    let start = at + normal * SHADOW_NORMAL_OFFSET_M;
    let near = screen_point(start, size);
    let far = screen_point(start + to_light * reach_m, size);
    let bias = SHADOW_DEPTH_BIAS_M * shadow.depth_per_meter;
    let scale = f32(shadow.scale);
    let steps = f32(shadow.steps);
    for (var step = 0u; step < shadow.steps; step += 1u) {
        let along = mix(near, far, step_place((f32(step) + noise) / steps, ends_at_light));
        if any(along.xy < vec2<f32>(0.0)) || any(along.xy >= size) {
            // Out of the screen: nothing more the camera sees can hide the light.
            break;
        }
        let cell = vec2<i32>(along.xy / scale);
        let front_back = textureLoad(depths, cell, 0).rg;
        if is_inside(along.z, front_back, bias) {
            return 0.0;
        }
        // Behind what the screen shows: inside what it hides there, if anything. Most steps stand in front of it,
        // and do not read the hidden layer.
        if along.z >= front_back.y && is_inside(along.z, textureLoad(hidden, cell, 0).rg, bias) {
            return 0.0;
        }
    }
    return 1.0;
}

// How much of the light of `channel` reaches the surface at `at`, of `normal`: 1 for a channel without a light.
// The meshes' shadow first: a single read, which spares the march where it is dark.
fn channel_visibility(channel: u32, at: vec3<f32>, normal: vec3<f32>, size: vec2<f32>, noise: f32) -> f32 {
    let light = shadow.lights[channel];
    let reach_m = shadow.reaches[channel];
    switch u32(light.w) {
        case SUN: {
            let by_mesh = mesh_visibility(channel, at, normal, light.xyz);
            if by_mesh <= 0.0 {
                return 0.0;
            }
            return min(by_mesh, light_visibility(at, normal, light.xyz, reach_m, false, size, noise));
        }
        case POINT: {
            let to_light = light.xyz - at;
            let distance = length(to_light);
            if distance >= reach_m {
                // Beyond the light's range: it lights nothing here.
                return 1.0;
            }
            let direction = to_light / max(distance, SHADOW_LIGHT_CLEARANCE_M);
            let by_mesh = mesh_visibility(channel, at, normal, direction);
            if by_mesh <= 0.0 {
                return 0.0;
            }
            let reach_to_light = distance - SHADOW_LIGHT_CLEARANCE_M;
            return min(by_mesh, light_visibility(at, normal, direction, reach_to_light, true, size, noise));
        }
        default: {
            return 1.0;
        }
    }
}

@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let cell = vec2<i32>(position.xy);
    let front = textureLoad(depths, cell, 0).r;
    if front >= FAR_DEPTH {
        return vec4<f32>(1.0);
    }
    let normal = octahedral_decode(textureLoad(guide, cell, 0).rg);
    let size = vec2<f32>(textureDimensions(depth_target));
    let at = world_position(screen_position(position.xy), size, front);
    let noise = shadow_noise(position.xy);
    var visibility = vec4<f32>(1.0);
    for (var channel = 0u; channel < SHADOW_CHANNELS; channel += 1u) {
        visibility[channel] = channel_visibility(channel, at, normal, size, noise);
    }
    return visibility;
}
