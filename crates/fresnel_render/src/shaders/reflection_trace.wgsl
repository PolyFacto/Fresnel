// Screen-space reflections, the rays (`reflection_pass.rs`, ADR 0084). Each pixel of the rays reflects the view about
// its surface, its fine relief smoothed, and walks that way across the screen through the G-buffer's depth and the
// pyramid brought down from it: the camera is orthographic, so a straight way in the world is straight on the screen
// and in depth. Where the ray enters what the screen shows, it takes the light the previous frame showed there.
// Follows `view.wgsl`, `octahedral.wgsl`, `screen_triangle.wgsl`, `gbuffer.wgsl`, `thickness.wgsl` and
// `reflection_settings.wgsl`.

// Reads the light buffer between its texels, where the motion leads.
@group(3) @binding(0)
var light_sampler: sampler;
// The light buffer as the previous frame left it: lit, times that frame's exposure.
@group(3) @binding(1)
var previous_light: texture_2d<f32>;
// The G-buffer's depth brought down (`depth_pyramid.rs`): at its mip `n`, the nearest depth of each square of
// `2^(n + 1)` pixels a side.
@group(3) @binding(2)
var depth_pyramid: texture_2d<f32>;

// Meters a ray starts off its surface, along the normal.
const NORMAL_OFFSET_M: f32 = 0.02;
// Meters between two depths that tell nothing apart.
const DEPTH_BIAS_M: f32 = 0.02;
// Meters of depth a surface is taken to slope by across a pixel of the screen, at most: steeper, it is seen edge on.
const SLOPE_M: f32 = 0.03;
// Meters behind its front anything is taken to fill, at least: the thickness held along a silhouette falls to
// nothing, and a ray crossing its front between two of its ragged pixels would go through to what stands behind.
const LEAST_FILLED_M: f32 = 0.1;
// Pixels a ray is taken past the side of a square it leaves, for the square read next to be the one it comes into.
const SIDE_NUDGE: f32 = 0.01;
// What a ray gone behind something strides over between two depths, as a share of how far it has gone behind it.
const BEHIND_STRIDE: f32 = 0.25;
// The share of its depths a ray may read without hurrying: past it, each read takes it at least as far as reaching
// its end with those left asks, pixels unread, the pyramid left aside.
const UNHURRIED_READS: f32 = 0.5;
// The share of its way at which a ray crosses a side it goes along: never.
const NEVER: f32 = 1e30;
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

// Where a ray enters what the screen shows.
struct Entry {
    // The share of its way at which it enters; negative if it enters nothing.
    share: f32,
    // Where on the screen, in pixels, the light it meets is taken.
    light: vec2<f32>,
}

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

// Meters behind its front what `cell` shows is taken to fill: the thickness the G-buffer holds, or the assumed one
// where it holds none, unknown (a plain sprite) or left out because the surface casts its shadows by its mesh
// (ADR 0061). A ray is not a shadow: without a thickness, one passing under a brazier's bowl would go through it and
// bring back the fire above.
fn filled_m(cell: vec2<i32>) -> f32 {
    let stored = load_thickness(cell);
    let held_m = decode_thickness(stored, reflection.thickness_m);
    return max(select(held_m, reflection.thickness_m, stored <= LEAST_KNOWN_THICKNESS), LEAST_FILLED_M);
}

// The nearest depth of the square `square` of the level `level` of the depth pyramid: a pixel of the depth buffer at
// level 0, `2^level` pixels a side above. The last square of a side holds what halving left out.
fn nearest_depth(square: vec2<i32>, level: u32) -> f32 {
    if level == 0u {
        let last = vec2<i32>(textureDimensions(depth_target)) - 1;
        return load_depth(clamp(square, vec2<i32>(0), last));
    }
    let mip = i32(level) - 1;
    let last = vec2<i32>(textureDimensions(depth_pyramid, mip)) - 1;
    return textureLoad(depth_pyramid, clamp(square, vec2<i32>(0), last), mip).r;
}

// Where a ray going from `near` by `delta` on the screen enters what the screen shows, reading `reflection.steps`
// depths at most. It walks through the depth pyramid: a square it stays in front of is crossed in one stride, then a
// coarser one is tried; a square it may go behind something in is read a level finer, down to the pixels, each of
// which the ray then visits: it skips nothing, however small. Behind what a pixel shows, the ray has entered it if it
// lies before its back. It may have come in through its front, and takes the light there; or from behind and below
// (the underside of a bowl, which the camera does not see), and takes the light of the edge it went under, the
// nearest the screen shows of that underside. Behind its back, the ray goes on behind it, pixel by pixel at first,
// then by strides growing with how far it has gone so: what shows past something whose back is a guess need not be
// found to the pixel, and a ray behind a pillar would spend all its depths on it.
fn entry(near: vec3<f32>, delta: vec3<f32>) -> Entry {
    let depth_per_meter = view.forward.w;
    let bias = DEPTH_BIAS_M * depth_per_meter;
    let slope = SLOPE_M * depth_per_meter;
    let coarsest = textureNumLevels(depth_pyramid);
    let is_forward = delta.xy >= vec2<f32>(0.0);
    let nudge = select(vec2<f32>(-SIDE_NUDGE), vec2<f32>(SIDE_NUDGE), is_forward);
    let side_ahead = select(vec2<f32>(0.0), vec2<f32>(1.0), is_forward);
    let share_per_pixel = select(1.0 / delta.xy, vec2<f32>(NEVER), delta.xy == vec2<f32>(0.0));
    let least_stride = SIDE_NUDGE / max(abs(delta.x), abs(delta.y));
    let hurries_from = u32(f32(reflection.steps) * UNHURRIED_READS);
    var share = 0.0;
    var level = 0u;
    var was_behind = false;
    var edge = vec2<f32>(0.0);
    var went_behind = 0.0;
    for (var read = 0u; read < reflection.steps && share < 1.0; read += 1u) {
        let hurries = read >= hurries_from;
        level = select(level, 0u, hurries);
        let side = f32(1u << level);
        let square = vec2<i32>(floor((near.xy + delta.xy * share + nudge) / side));
        let crossings = ((vec2<f32>(square) + side_ahead) * side - near.xy) * share_per_pixel;
        let hurried_stride = select(0.0, (1.0 - share) / f32(reflection.steps - read), hurries);
        let leaves = min(max(min(crossings.x, crossings.y), share + max(least_stride, hurried_stride)), 1.0);
        let deepest = near.z + delta.z * select(share, leaves, delta.z > 0.0);
        let front = nearest_depth(square, level);
        // The ray's own pixel shows the surface it leaves.
        if read == 0u || deepest <= front + bias {
            // A coarser square is tried once the ray leaves the one this square is a quarter of: within it, that
            // coarser square is the one it could not cross, beside something nearer.
            let is_across = crossings.x <= crossings.y;
            let index = select(square.y, square.x, is_across);
            let is_last_half = ((index & 1) == 1) == select(is_forward.y, is_forward.x, is_across);
            share = leaves;
            level = min(level + u32(is_last_half), coarsest);
            was_behind = false;
            continue;
        }
        if level > 0u {
            level -= 1u;
            continue;
        }
        let behind = deepest - front;
        let filled = filled_m(square) * depth_per_meter;
        let middle = vec2<f32>(square) + 0.5;
        if !was_behind {
            // How far behind the front it has just passed a ray may be found: what it moved in depth across the
            // pixel, and what the front itself did, sloping away.
            let sunk = abs(delta.z) * (leaves - share) + slope;
            if behind < filled + sunk {
                let passes = (front + bias - near.z) / delta.z;
                if delta.z > 0.0 && passes >= share {
                    let hit = min(passes, leaves);
                    return Entry(hit, near.xy + delta.xy * hit);
                }
                // Behind already as it came into the pixel: a silhouette, whose light is the pixel's.
                return Entry(share, middle);
            }
            edge = middle;
            went_behind = share;
        } else if behind < filled {
            return Entry(share, edge);
        }
        was_behind = true;
        share = leaves + (leaves - went_behind) * BEHIND_STRIDE;
    }
    return Entry(-1.0, vec2<f32>(0.0));
}

@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> Traced {
    let none = Traced(vec4<f32>(0.0), vec2<f32>(0.0));
    if reflection.light_scale <= 0.0 || reflection.intensity <= 0.0 {
        return none;
    }
    let pixel = ray_pixel(vec2<i32>(position.xy));
    let depth = load_depth(pixel);
    if depth >= FAR_DEPTH {
        return none;
    }
    let own_roughness = reflecting_roughness(pixel);
    if own_roughness >= reflection.max_roughness {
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
    let found = entry(near, delta);
    if found.share < 0.0 {
        return none;
    }
    let cell = vec2<i32>(found.light);
    if load_depth(cell) >= FAR_DEPTH {
        return none;
    }
    let uv = found.light / size;
    let previous_uv = uv - load_motion(cell);
    if any(previous_uv < vec2<f32>(0.0)) || any(previous_uv > vec2<f32>(1.0)) {
        // Off the screen at the previous frame: its light is unknown.
        return none;
    }
    let previous = textureSampleLevel(previous_light, light_sampler, previous_uv, 0.0).rgb;
    let light = min(previous * reflection.light_scale, vec3<f32>(MAX_LIGHT));
    let from_edge = min(min(uv.x, uv.y), min(1.0 - uv.x, 1.0 - uv.y));
    let trust = smoothstep(0.0, EDGE_FADE, from_edge)
        * (1.0 - smoothstep(reflection.max_roughness - FADE_SPAN, reflection.max_roughness, surface.roughness));
    return Traced(vec4<f32>(light, trust), vec2<f32>(found.share * reflection.reach_m * kept, surface.roughness));
}
