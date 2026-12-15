// Screen-space reflections, gathered at the screen's resolution (`reflection_pass.rs`, ADR 0084). Each pixel takes
// the mirror rays around it that started from its surface, over a disk as wide as its roughness' lobe is at the
// distance of what the rays hit: a foot's reflection stays sharp where it touches the floor and blurs away from it.
// Where the disk is under a pixel of the rays, the nearest rays alone. No noise, no history: a still picture does not
// change. Follows `view.wgsl`, `octahedral.wgsl`, `screen_triangle.wgsl`, `gbuffer.wgsl` and
// `reflection_settings.wgsl`.

// The rays' light, under this frame's exposure, and in alpha how far it can be trusted (`reflection_trace.wgsl`).
@group(3) @binding(1)
var traced: texture_2d<f32>;
// The rays' length in meters and the roughness they were found for.
@group(3) @binding(2)
var traced_ray: texture_2d<f32>;

// Rays gathered over the disk, besides the pixel's nearest.
const DISK_TAPS: u32 = 12u;
// The angle between two taps of the disk, which fills it evenly.
const GOLDEN_ANGLE: f32 = 2.39996323;
// The tangent of the half angle of the cone holding most of GGX's lobe, per unit of alpha.
const CONE_TANGENT: f32 = 0.57;
// The widest disk, in pixels of the rays.
const MAX_RADIUS: f32 = 32.0;
// The radius, in pixels of the rays, under which the disk holds the pixel's nearest rays alone.
const SHARP_RADIUS: f32 = 0.5;
// The least radius of a disk gathering rays sent at half the resolution, in pixels of the rays: the rays around the
// pixel, whichever of them it lies on.
const HALF_RESOLUTION_RADIUS: f32 = 0.75;
// Pixels of the rays from a pixel to the four rays around it telling how far the rays there went.
const NEIGHBOR_REACH: f32 = 1.5;
// Meters off the pixel's plane, and the cosine between normals, within which a ray started from the same surface.
const PLANE_TOLERANCE_M: f32 = 0.05;
const NORMAL_TOLERANCE: f32 = 0.9;
// Rec. 709's weights of red, green and blue in a light's luminance.
const LUMINANCE_WEIGHTS: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);

// The surface a pixel gathers the rays of.
struct Gatherer {
    // The pixel's center on the screen, and its depth buffer value.
    position: vec2<f32>,
    depth: f32,
    normal: vec3<f32>,
    // Meters off the surface's plane per pixel to the right, per pixel down and per unit of depth: the camera being
    // orthographic, depths alone tell how far off the plane another pixel lies.
    slopes: vec3<f32>,
}

// The rays gathered so far.
struct Gathered {
    // The rays' light, each weighed by its trust and calmed.
    light: vec3<f32>,
    // The sum of those weights.
    weight: f32,
    // The rays' trust, and how many of them there are.
    trust: f32,
    count: f32,
}

// Where the ray of a pixel of the rays starts within it, from its top-left corner, in pixels of the rays.
fn ray_start() -> vec2<f32> {
    return (vec2<f32>(ray_pixel(vec2<i32>(0))) + 0.5) / f32(reflection.scale);
}

// The pixel of the rays whose ray starts nearest to `point`, in pixels of the rays.
fn nearest_ray(point: vec2<f32>) -> vec2<i32> {
    let limit = vec2<i32>(textureDimensions(traced)) - 1;
    return clamp(vec2<i32>(floor(point - ray_start() + 0.5)), vec2<i32>(0), limit);
}

// Whether the ray of `cell` started from the surface of `gatherer`.
fn is_same_surface(cell: vec2<i32>, gatherer: Gatherer) -> bool {
    let pixel = ray_pixel(cell);
    let depth = load_depth(pixel);
    if depth >= FAR_DEPTH {
        return false;
    }
    let apart = vec3<f32>(vec2<f32>(pixel) + 0.5 - gatherer.position, depth - gatherer.depth);
    if abs(dot(apart, gatherer.slopes)) > PLANE_TOLERANCE_M {
        return false;
    }
    return dot(load_normal(pixel), gatherer.normal) > NORMAL_TOLERANCE;
}

// `gathered`, with the ray of `cell` weighing `weight` if it started from the surface of `gatherer`.
fn with_ray(gathered: Gathered, cell: vec2<i32>, weight: f32, gatherer: Gatherer) -> Gathered {
    if weight <= 0.0 || !is_same_surface(cell, gatherer) {
        return gathered;
    }
    let ray = textureLoad(traced, cell, 0);
    // A ray far brighter than the others weighs no more than they do: no sparkle.
    let calm = weight * ray.a / (1.0 + dot(ray.rgb, LUMINANCE_WEIGHTS));
    return Gathered(
        gathered.light + ray.rgb * calm,
        gathered.weight + calm,
        gathered.trust + ray.a * weight,
        gathered.count + weight,
    );
}

// The radius of the disk a pixel at `center`, in pixels of the rays, gathers rays over, in pixels of the rays: as
// wide as the lobe of the rays around is at the distance they went, those that found something.
fn disk_radius(center: vec2<f32>) -> f32 {
    var distance_m = 0.0;
    var roughness = 0.0;
    var found = 0.0;
    for (var index = 0; index < 5; index += 1) {
        let offsets = array<vec2<f32>, 5>(
            vec2<f32>(0.0), vec2<f32>(NEIGHBOR_REACH, 0.0), vec2<f32>(-NEIGHBOR_REACH, 0.0),
            vec2<f32>(0.0, NEIGHBOR_REACH), vec2<f32>(0.0, -NEIGHBOR_REACH),
        );
        let cell = nearest_ray(center + offsets[index]);
        let trust = textureLoad(traced, cell, 0).a;
        let ray = textureLoad(traced_ray, cell, 0).rg;
        distance_m += ray.x * trust;
        roughness += ray.y * trust;
        found += trust;
    }
    if found <= 0.0 {
        return 0.0;
    }
    let alpha = (roughness / found) * (roughness / found);
    let cone_m = CONE_TANGENT * alpha * distance_m / found;
    return min(cone_m * reflection.pixels_per_meter / f32(reflection.scale), MAX_RADIUS);
}

// The rays nearest to `center`, in pixels of the rays, blended by how near each starts: the ray of the pixel itself
// where it has one.
fn nearest_rays(center: vec2<f32>, gatherer: Gatherer) -> Gathered {
    let corner = center - ray_start();
    let first = floor(corner);
    let share = corner - first;
    var gathered = Gathered(vec3<f32>(0.0), 0.0, 0.0, 0.0);
    for (var y = 0; y <= 1; y += 1) {
        for (var x = 0; x <= 1; x += 1) {
            let toward = vec2<f32>(f32(x), f32(y));
            let weights = mix(1.0 - share, share, toward);
            let cell = nearest_ray(first + toward + ray_start());
            gathered = with_ray(gathered, cell, weights.x * weights.y, gatherer);
        }
    }
    return gathered;
}

// The rays over the disk of `radius` pixels of the rays around `center`, and the nearest to it.
fn disk_rays(center: vec2<f32>, radius: f32, gatherer: Gatherer) -> Gathered {
    var gathered = with_ray(Gathered(vec3<f32>(0.0), 0.0, 0.0, 0.0), nearest_ray(center), 1.0, gatherer);
    for (var tap = 0u; tap < DISK_TAPS; tap += 1u) {
        let angle = f32(tap) * GOLDEN_ANGLE;
        let offset = radius * sqrt((f32(tap) + 0.5) / f32(DISK_TAPS)) * vec2<f32>(cos(angle), sin(angle));
        gathered = with_ray(gathered, nearest_ray(center + offset), 1.0, gatherer);
    }
    return gathered;
}

@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(position.xy);
    let depth = load_depth(pixel);
    if depth >= FAR_DEPTH || reflection.intensity <= 0.0 || reflecting_roughness(pixel) >= reflection.max_roughness {
        return vec4<f32>(0.0);
    }
    let normal = load_normal(pixel);
    let across = vec2<f32>(dot(normal, view.right.xyz), -dot(normal, view.up.xyz)) / reflection.pixels_per_meter;
    let slopes = vec3<f32>(across, dot(normal, view.forward.xyz) / view.forward.w);
    let gatherer = Gatherer(position.xy, depth, normal, slopes);
    let center = position.xy / f32(reflection.scale);
    let radius = disk_radius(center);
    var gathered: Gathered;
    if radius < SHARP_RADIUS {
        gathered = nearest_rays(center, gatherer);
    } else {
        let least = select(0.0, HALF_RESOLUTION_RADIUS, reflection.scale > 1u);
        gathered = disk_rays(center, max(radius, least), gatherer);
    }
    if gathered.weight <= 0.0 {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(gathered.light / gathered.weight, reflection.intensity * gathered.trust / gathered.count);
}
