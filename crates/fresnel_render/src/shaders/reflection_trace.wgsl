// Screen-space reflections, the rays (`reflection_pass.rs`, ADR 0084). Each pixel of the rays reflects the view about
// its surface, its fine relief smoothed, and walks that way across the screen through the G-buffer's depth: the
// camera is orthographic, so a straight way in the world is straight on the screen and in depth. Where the ray enters
// what the screen shows, it takes the light the previous frame showed there. Follows `view.wgsl`, `octahedral.wgsl`,
// `screen_triangle.wgsl`, `gbuffer.wgsl`, `thickness.wgsl` and `reflection_settings.wgsl`.

// Reads the light buffer between its texels, where the motion leads.
@group(3) @binding(0)
var light_sampler: sampler;
// The light buffer as the previous frame left it: lit, times that frame's exposure.
@group(3) @binding(1)
var previous_light: texture_2d<f32>;

// Meters a ray starts off its surface, along the normal.
const NORMAL_OFFSET_M: f32 = 0.02;
// Meters between two depths that tell nothing apart.
const DEPTH_BIAS_M: f32 = 0.02;
// Steps crowd near the pixel, for a prop's reflection to touch its foot: the `n`-th of `N` at
// `(n / N)^SPACING_POWER` of the way.
const SPACING_POWER: f32 = 1.6;
// Halvings refining where a ray entered a surface.
const REFINEMENTS: u32 = 5u;
// How many step lengths behind a front a ray may be found and still have entered it during the step: what casts by
// its mesh and holds no thickness is still entered from its front.
const CROSSING_STEPS: f32 = 1.5;
// The share of the screen, from each edge, over which what is reflected fades out.
const EDGE_FADE: f32 = 0.08;
// Screen pixels a ray must cross to find anything but its own surface.
const MIN_RAY_PIXELS: f32 = 1.0;
// The depth buffer's value rays stop short of: nothing is drawn at the far plane.
const DEEPEST: f32 = 0.99999;
// The most light a ray brings back, times the exposure: what half floats hold.
const MAX_LIGHT: f32 = 65000.0;

// Pixels between the normals averaged around a pixel, in pixels of the rays: 3 × 3 of them.
const NORMAL_SPACING: f32 = 2.0;
// The least cosine between a pixel's normal and a neighbor's for both to face the same way.
const SAME_FACING: f32 = 0.7;
// The squared length under which the mean of the normals around a pixel says nothing.
const MIN_MEAN_LENGTH_SQUARED: f32 = 0.0001;
// How much the normals' spread around a pixel adds to GGX's alpha squared, per unit of spread, and at most
// (Kaplanyan and Hill, "Filtering Distributions of Normals for Shading Antialiasing", 2016).
const SPREAD_TO_ALPHA_SQUARED: f32 = 2.0;
const MAX_SPREAD_ALPHA_SQUARED: f32 = 0.18;

struct Traced {
    // The light found, under this frame's exposure; in alpha, how far it can be trusted, 0 for none.
    @location(0) light: vec4<f32>,
    // Meters to what was hit; the roughness the reflection was found for, the surface's relief included.
    @location(1) ray: vec2<f32>,
}

// A surface as its reflection sees it: its relief finer than a few pixels averaged into a smoother normal and a
// rougher surface, so that a bump a pixel wide does not send its ray elsewhere than its neighbors'.
struct Smoothed {
    normal: vec3<f32>,
    roughness: f32,
}

// The surface around `pixel`, of `normal` and `roughness` there: the normals of the 3 × 3 pixels around it,
// `spacing` apart, that face the same way, averaged; their spread widens the lobe.
fn smoothed_surface(pixel: vec2<i32>, normal: vec3<f32>, roughness: f32, spacing: f32) -> Smoothed {
    let limit = vec2<i32>(textureDimensions(normal_target)) - 1;
    var sum = vec3<f32>(0.0);
    var count = 0.0;
    for (var y = -1; y <= 1; y += 1) {
        for (var x = -1; x <= 1; x += 1) {
            let there = clamp(pixel + vec2<i32>(vec2<f32>(f32(x), f32(y)) * spacing), vec2<i32>(0), limit);
            let other = load_normal(there);
            if dot(other, normal) > SAME_FACING {
                sum += other;
                count += 1.0;
            }
        }
    }
    let mean = sum / max(count, 1.0);
    let length_squared = dot(mean, mean);
    if length_squared < MIN_MEAN_LENGTH_SQUARED {
        return Smoothed(normal, roughness);
    }
    let spread = (1.0 - length_squared) / length_squared;
    let alpha_squared = pow(roughness, 4.0) + min(SPREAD_TO_ALPHA_SQUARED * spread, MAX_SPREAD_ALPHA_SQUARED);
    return Smoothed(mean * inverseSqrt(length_squared), sqrt(sqrt(alpha_squared)));
}

// Where `world` shows on a screen of `size` pixels, from its top-left corner, and its depth buffer value.
fn screen_point(world: vec3<f32>, size: vec2<f32>) -> vec3<f32> {
    let clip = view.view_projection * vec4<f32>(world, 1.0);
    let device = clip.xyz / clip.w;
    return vec3<f32>((device.x * 0.5 + 0.5) * size.x, (0.5 - device.y * 0.5) * size.y, device.z);
}

// How far along the way from `near` by `delta` a ray stays on a screen of `size` pixels and within the depths drawn:
// a share of the way, from 0 to 1.
fn share_on_screen(near: vec3<f32>, delta: vec3<f32>, size: vec2<f32>) -> f32 {
    let low = vec3<f32>(0.5, 0.5, 0.0);
    let high = vec3<f32>(size - 0.5, DEEPEST);
    var share = 1.0;
    for (var axis = 0u; axis < 3u; axis += 1u) {
        if delta[axis] > 0.0 {
            share = min(share, (high[axis] - near[axis]) / delta[axis]);
        } else if delta[axis] < 0.0 {
            share = min(share, (low[axis] - near[axis]) / delta[axis]);
        }
    }
    return max(share, 0.0);
}

// The share of the way from `near` by `delta`, `reach_m` long, at which a ray enters what the screen shows, or a
// negative number if it enters nothing. A step lying behind what the screen shows has entered it if it lies before
// its back; behind it by more, the ray goes on behind it.
fn entry_share(near: vec3<f32>, delta: vec3<f32>, reach_m: f32) -> f32 {
    let depth_per_meter = view.forward.w;
    let bias = DEPTH_BIAS_M * depth_per_meter;
    let steps = f32(reflection.steps);
    var before = 0.0;
    for (var step = 0u; step < reflection.steps; step += 1u) {
        let share = pow((f32(step) + 0.5) / steps, SPACING_POWER);
        let along = near + delta * share;
        let cell = vec2<i32>(along.xy);
        let behind = along.z - load_depth(cell);
        if behind > bias {
            let step_m = (share - before) * reach_m;
            let known_m = decode_thickness(load_thickness(cell), reflection.thickness_m);
            let thickness = max(known_m, step_m * CROSSING_STEPS) * depth_per_meter + bias;
            if behind < thickness {
                // Entered between `before` and `share`: halve towards the front.
                var low = before;
                var high = share;
                for (var halving = 0u; halving < REFINEMENTS; halving += 1u) {
                    let middle = 0.5 * (low + high);
                    let point = near + delta * middle;
                    if point.z - load_depth(vec2<i32>(point.xy)) > bias {
                        high = middle;
                    } else {
                        low = middle;
                    }
                }
                return high;
            }
        }
        before = share;
    }
    return -1.0;
}

@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> Traced {
    let none = Traced(vec4<f32>(0.0), vec2<f32>(0.0));
    if reflection.light_scale <= 0.0 {
        return none;
    }
    let pixel = ray_pixel(vec2<i32>(position.xy));
    let depth = load_depth(pixel);
    if depth >= FAR_DEPTH {
        return none;
    }
    let own_roughness = reflecting_roughness(pixel);
    if own_roughness >= MAX_ROUGHNESS {
        return none;
    }
    let spacing = NORMAL_SPACING * f32(reflection.scale);
    let surface = smoothed_surface(pixel, load_normal(pixel), own_roughness, spacing);
    let direction = reflect(view.forward.xyz, surface.normal);
    if dot(direction, surface.normal) <= 0.0 {
        return none;
    }
    let size = vec2<f32>(textureDimensions(depth_target));
    let start = world_position(vec2<f32>(pixel) + 0.5, size, depth) + surface.normal * NORMAL_OFFSET_M;
    let near = screen_point(start, size);
    let whole = screen_point(start + direction * reflection.reach_m, size) - near;
    let kept = share_on_screen(near, whole, size);
    let delta = whole * kept;
    if length(delta.xy) < MIN_RAY_PIXELS {
        return none;
    }
    let reach_m = reflection.reach_m * kept;
    let hit = entry_share(near, delta, reach_m);
    if hit < 0.0 {
        return none;
    }
    let point = near + delta * hit;
    let cell = vec2<i32>(point.xy);
    if load_depth(cell) >= FAR_DEPTH {
        return none;
    }
    let uv = point.xy / size;
    let previous_uv = uv - load_motion(cell);
    if any(previous_uv < vec2<f32>(0.0)) || any(previous_uv > vec2<f32>(1.0)) {
        // Off the screen at the previous frame: its light is unknown.
        return none;
    }
    let previous = textureSampleLevel(previous_light, light_sampler, previous_uv, 0.0).rgb;
    let light = min(previous * reflection.light_scale, vec3<f32>(MAX_LIGHT));
    let from_edge = min(min(uv.x, uv.y), min(1.0 - uv.x, 1.0 - uv.y));
    let trust = smoothstep(0.0, EDGE_FADE, from_edge)
        * (1.0 - smoothstep(FADE_ROUGHNESS, MAX_ROUGHNESS, surface.roughness));
    return Traced(vec4<f32>(light, trust), vec2<f32>(hit * reach_m, surface.roughness));
}
