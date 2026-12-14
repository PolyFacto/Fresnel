// PROTOTYPE (issue #192): screen-space reflections, resolved at the screen's resolution. Each pixel gathers the
// rays around it that started from its surface, over a disk: as wide as its roughness' lobe is at the distance of
// what its ray hit (mirror rays), or a few pixels (rays drawn from the lobe); then blends with its history. Follows
// `view.wgsl`, `octahedral.wgsl`, `screen_triangle.wgsl`, `gbuffer.wgsl` and `reflection_settings.wgsl`.

@group(2) @binding(0)
var<uniform> reflection: ReflectionSettings;
@group(2) @binding(1)
var history_sampler: sampler;
@group(2) @binding(2)
var traced: texture_2d<f32>;
@group(2) @binding(3)
var traced_distance: texture_2d<f32>;
@group(2) @binding(4)
var history: texture_2d<f32>;

const TAPS: u32 = 12u;
const GOLDEN_ANGLE: f32 = 2.39996323;
const RESOLVE_TAU: f32 = 6.2831853;
// The tangent of the half angle of the cone holding most of GGX's lobe, per unit of alpha.
const CONE_TANGENT: f32 = 0.57;
// The widest disk, in pixels of the rays.
const MAX_RADIUS: f32 = 32.0;
// The disk gathering rays drawn from the lobe, in pixels of the rays, at the least and the most roughness.
const STOCHASTIC_RADII: vec2<f32> = vec2<f32>(1.0, 6.0);
// Meters off the pixel's plane, and the cosine between normals, within which a ray started from the same surface.
const PLANE_TOLERANCE_M: f32 = 0.05;
const NORMAL_TOLERANCE: f32 = 0.9;
const NEIGHBOR_REACH: f32 = 1.5;

// The pixel of the screen the pixel of the rays `cell` started from.
fn source_pixel(cell: vec2<i32>) -> vec2<i32> {
    return vec2<i32>((vec2<f32>(cell) + 0.5) * f32(reflection.scale));
}

// 1 where the ray of `cell` started from the surface of `normal` through `at`, 0 elsewhere.
fn same_surface(cell: vec2<i32>, at: vec3<f32>, normal: vec3<f32>, size: vec2<f32>) -> f32 {
    let pixel = source_pixel(cell);
    let depth = load_depth(pixel);
    if depth >= FAR_DEPTH {
        return 0.0;
    }
    let there = world_position(vec2<f32>(pixel) + 0.5, size, depth);
    if abs(dot(there - at, normal)) > PLANE_TOLERANCE_M {
        return 0.0;
    }
    return select(0.0, 1.0, dot(load_normal(pixel), normal) > NORMAL_TOLERANCE);
}

@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(position.xy);
    let depth = load_depth(pixel);
    if depth >= FAR_DEPTH || reflection.mode == 0u {
        return vec4<f32>(0.0);
    }
    let size = vec2<f32>(textureDimensions(depth_target));
    let at = world_position(position.xy, size, depth);
    let normal = load_normal(pixel);
    let stored = textureLoad(orm_target, pixel, 0).g;
    let roughness = max(prototype_roughness(stored, normal, at), REFLECTION_MIN_ROUGHNESS);
    if roughness >= reflection.max_roughness {
        return vec4<f32>(0.0);
    }
    let scale = f32(reflection.scale);
    let limit = vec2<i32>(textureDimensions(traced)) - 1;
    let center = position.xy / scale;

    // How far the rays around went, those that found something.
    var distance_m = 0.0;
    var found = 0.0;
    var lobe = 0.0;
    for (var index = 0; index < 5; index += 1) {
        let offsets = array<vec2<f32>, 5>(
            vec2<f32>(0.0), vec2<f32>(NEIGHBOR_REACH, 0.0), vec2<f32>(-NEIGHBOR_REACH, 0.0),
            vec2<f32>(0.0, NEIGHBOR_REACH), vec2<f32>(0.0, -NEIGHBOR_REACH),
        );
        let cell = clamp(vec2<i32>(center + offsets[index]), vec2<i32>(0), limit);
        let near_trust = textureLoad(traced, cell, 0).a;
        let ray = textureLoad(traced_distance, cell, 0);
        distance_m += ray.r * near_trust;
        lobe += ray.g * near_trust;
        found += near_trust;
    }
    var radius = (scale - 1.0) * 0.75;
    if reflection.mode == MODE_MIRROR {
        if found > 0.0 {
            let widened = lobe / found;
            let cone = CONE_TANGENT * widened * widened * distance_m / found;
            radius = max(radius, cone * reflection.pixels_per_meter / scale);
        }
    } else {
        let share = saturate(roughness / reflection.max_roughness);
        radius = max(radius, mix(STOCHASTIC_RADII.x, STOCHASTIC_RADII.y, share));
    }
    radius = min(radius, MAX_RADIUS);

    let animates = reflection.mode == MODE_STOCHASTIC || reflection.current_share < 1.0;
    var turn = 0.0;
    if animates {
        turn = RESOLVE_TAU * reflection_noise(position.xy, reflection.frame);
    }
    var light = vec3<f32>(0.0);
    var trusted = 0.0;
    var total = 0.0;
    var trust = 0.0;
    var least = vec3<f32>(1e9);
    var most = vec3<f32>(0.0);
    for (var tap = 0u; tap <= TAPS; tap += 1u) {
        // The last tap is the pixel's own ray.
        var offset = vec2<f32>(0.0);
        if tap < TAPS {
            let angle = f32(tap) * GOLDEN_ANGLE + turn;
            offset = radius * sqrt((f32(tap) + 0.5) / f32(TAPS)) * vec2<f32>(cos(angle), sin(angle));
        }
        let cell = clamp(vec2<i32>(center + offset), vec2<i32>(0), limit);
        let weight = same_surface(cell, at, normal, size);
        let ray = textureLoad(traced, cell, 0);
        // A ray far brighter than the others weighs no more than they do: no sparkle.
        let calm = weight / (1.0 + dot(ray.rgb, vec3<f32>(0.2126, 0.7152, 0.0722)));
        light += ray.rgb * ray.a * calm;
        trusted += ray.a * calm;
        trust += ray.a * weight;
        total += weight;
        if ray.a * weight > 0.0 {
            least = min(least, ray.rgb);
            most = max(most, ray.rgb);
        }
    }
    var resolved = vec4<f32>(0.0);
    if trusted > 0.0 {
        resolved = vec4<f32>(light / trusted, trust / max(total, 1.0));
    }
    if reflection.current_share >= 1.0 || reflection.has_history == 0u {
        return resolved;
    }
    let previous_uv = position.xy / size - load_motion(pixel);
    if any(previous_uv < vec2<f32>(0.0)) || any(previous_uv > vec2<f32>(1.0)) {
        return resolved;
    }
    var kept = textureSampleLevel(history, history_sampler, previous_uv, 0.0);
    if trusted > 0.0 {
        kept = vec4<f32>(clamp(kept.rgb, least, most), kept.a);
    }
    return mix(kept, resolved, reflection.current_share);
}
