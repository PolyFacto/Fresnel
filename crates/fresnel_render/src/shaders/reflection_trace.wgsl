// PROTOTYPE (issue #192): screen-space reflections, the rays. Each pixel of the rays reflects the view about its
// surface (or about a facet drawn from its roughness' lobe), and walks that way across the screen through the
// G-buffer's depth; the camera is orthographic, so a straight way in the world is straight on the screen and in
// depth. Where it enters what the screen shows, it takes the light the previous frame showed there. Follows
// `view.wgsl`, `octahedral.wgsl`, `screen_triangle.wgsl`, `gbuffer.wgsl`, `thickness.wgsl` and
// `reflection_settings.wgsl`.

@group(2) @binding(0)
var<uniform> reflection: ReflectionSettings;
@group(2) @binding(1)
var light_sampler: sampler;
// The light buffer as the previous frame left it: lit, times the exposure.
@group(2) @binding(2)
var previous_light: texture_2d<f32>;

// Meters a ray starts off its surface, along the normal.
const NORMAL_OFFSET_M: f32 = 0.02;
// Meters between two depths that tell nothing apart.
const DEPTH_BIAS_M: f32 = 0.02;
// Steps crowd near the pixel: the `n`-th of `N` at `(n / N)^SPACING_POWER` of the way.
const SPACING_POWER: f32 = 1.6;
// Halvings refining where a ray entered a surface.
const REFINEMENTS: u32 = 5u;
// How many step lengths behind a front a ray may be found and still have entered it during the step.
const CROSSING_STEPS: f32 = 1.5;
// The share of the screen, from each edge, over which what is reflected fades out.
const EDGE_FADE: f32 = 0.08;
// The part of the lobe's tail left out of the rays drawn: its rarest directions, which make fireflies.
const LOBE_TAIL: f32 = 0.2;
const TAU: f32 = 6.2831853;

struct Traced {
    // The light found, times the exposure; in alpha, how far it can be trusted, 0 for none.
    @location(0) color: vec4<f32>,
    // Meters to what was hit; the roughness the reflection was found for, the surface's relief included.
    @location(1) distance_m: vec4<f32>,
}

fn screen_point(world: vec3<f32>, size: vec2<f32>) -> vec3<f32> {
    let clip = view.view_projection * vec4<f32>(world, 1.0);
    let device = clip.xyz / clip.w;
    return vec3<f32>((device.x * 0.5 + 0.5) * size.x, (0.5 - device.y * 0.5) * size.y, device.z);
}

// A facet of a surface of `normal` and GGX `alpha`, seen from `to_view`, drawn from those the viewer sees (Heitz,
// "Sampling the GGX Distribution of Visible Normals", 2018) by `u`, two numbers from 0 to 1.
fn visible_facet(normal: vec3<f32>, to_view: vec3<f32>, alpha: f32, u: vec2<f32>) -> vec3<f32> {
    let helper = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), abs(normal.z) < 0.9);
    let tangent = normalize(cross(helper, normal));
    let bitangent = cross(normal, tangent);
    let local_view = vec3<f32>(dot(to_view, tangent), dot(to_view, bitangent), dot(to_view, normal));
    let stretched = normalize(vec3<f32>(alpha * local_view.xy, local_view.z));
    let length_squared = dot(stretched.xy, stretched.xy);
    var first = vec3<f32>(1.0, 0.0, 0.0);
    if length_squared > 1e-8 {
        first = vec3<f32>(-stretched.y, stretched.x, 0.0) * inverseSqrt(length_squared);
    }
    let second = cross(stretched, first);
    let radius = sqrt(u.x * (1.0 - LOBE_TAIL));
    let angle = TAU * u.y;
    let p1 = radius * cos(angle);
    let share = 0.5 * (1.0 + stretched.z);
    let p2 = (1.0 - share) * sqrt(1.0 - p1 * p1) + share * radius * sin(angle);
    let facet = p1 * first + p2 * second + sqrt(max(1.0 - p1 * p1 - p2 * p2, 0.0)) * stretched;
    let local = normalize(vec3<f32>(alpha * facet.xy, max(facet.z, 0.0)));
    return normalize(local.x * tangent + local.y * bitangent + local.z * normal);
}

// How far along the way from `near` by `delta` it stays on a screen of `size` and within the depths drawn: a share
// of it, from 0 to 1.
fn share_on_screen(near: vec3<f32>, delta: vec3<f32>, size: vec2<f32>) -> f32 {
    let low = vec3<f32>(0.5, 0.5, 0.0);
    let high = vec3<f32>(size - 0.5, 0.99999);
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

@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> Traced {
    let none = Traced(vec4<f32>(0.0), vec4<f32>(0.0));
    let pixel = vec2<i32>(position.xy * f32(reflection.scale));
    let depth = load_depth(pixel);
    if depth >= FAR_DEPTH {
        return none;
    }
    let size = vec2<f32>(textureDimensions(depth_target));
    let at = world_position(vec2<f32>(pixel) + 0.5, size, depth);
    let sharp_normal = load_normal(pixel);
    let stored = textureLoad(orm_target, pixel, 0).g;
    let own = max(prototype_roughness(stored, sharp_normal, at), REFLECTION_MIN_ROUGHNESS);
    if own >= reflection.max_roughness {
        return none;
    }
    let smoothed = smoothed_surface(pixel, sharp_normal, own, NORMAL_SPACING * f32(reflection.scale));
    let normal = smoothed.normal;
    let roughness = smoothed.roughness;
    let incoming = view.forward.xyz;
    var facet = normal;
    if reflection.mode == MODE_STOCHASTIC {
        let u = vec2<f32>(
            reflection_noise(position.xy, reflection.frame),
            reflection_noise(position.xy + vec2<f32>(47.0, 17.0), reflection.frame * 3u),
        );
        facet = visible_facet(normal, -incoming, roughness * roughness, u);
    }
    let direction = reflect(incoming, facet);
    if dot(direction, normal) <= 0.0 {
        return none;
    }
    let start = at + normal * NORMAL_OFFSET_M;
    let near = screen_point(start, size);
    let whole = screen_point(start + direction * reflection.reach_m, size) - near;
    let kept = share_on_screen(near, whole, size);
    let delta = whole * kept;
    let reach_m = reflection.reach_m * kept;
    if length(delta.xy) < 1.0 {
        return none;
    }
    let bias = DEPTH_BIAS_M * reflection.depth_per_meter;
    let steps = f32(reflection.steps);
    var noise = 0.5;
    if reflection.mode == MODE_STOCHASTIC || reflection.current_share < 1.0 {
        noise = reflection_noise(position.xy + vec2<f32>(11.0, 5.0), reflection.frame);
    } else {
        noise = 0.5;
    }
    var before = 0.0;
    var hit = -1.0;
    for (var step = 0u; step < reflection.steps; step += 1u) {
        let share = pow((f32(step) + noise) / steps, SPACING_POWER);
        let along = near + delta * share;
        let cell = vec2<i32>(along.xy);
        let front = load_depth(cell);
        let behind = along.z - front;
        if behind > bias {
            let step_m = (share - before) * reach_m;
            let known_m = decode_thickness(load_thickness(cell), reflection.thickness_m);
            let thickness = max(known_m, step_m * CROSSING_STEPS) * reflection.depth_per_meter + bias;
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
                hit = high;
                break;
            }
        }
        before = share;
    }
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
        return none;
    }
    let light = textureSampleLevel(previous_light, light_sampler, previous_uv, 0.0).rgb;
    let from_edge = min(min(uv.x, uv.y), min(1.0 - uv.x, 1.0 - uv.y));
    let edge = smoothstep(0.0, EDGE_FADE, from_edge);
    let rough = 1.0 - smoothstep(reflection.fade_roughness, reflection.max_roughness, roughness);
    return Traced(vec4<f32>(light, edge * rough), vec4<f32>(hit * reach_m, roughness, 0.0, 0.0));
}
