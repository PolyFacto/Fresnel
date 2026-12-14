// PROTOTYPE (issue #192): what the reflections' shaders share. Follows `view.wgsl`.

// `GpuReflectionSettings` in `reflection_pass.rs`.
struct ReflectionSettings {
    // 0 off, 1 mirror rays blurred, 2 rays drawn from the lobe.
    mode: u32,
    // Screen pixels along each side of a pixel of the rays: 1 or 2.
    scale: u32,
    steps: u32,
    frame: u32,
    reach_m: f32,
    depth_per_meter: f32,
    thickness_m: f32,
    pixels_per_meter: f32,
    max_roughness: f32,
    fade_roughness: f32,
    current_share: f32,
    has_history: u32,
}

const MODE_MIRROR: u32 = 1u;
const MODE_STOCHASTIC: u32 = 2u;

const REFLECTION_MIN_ROUGHNESS: f32 = 0.045;

// The roughness of a surface of `normal` at `at`, the prototype's polished floor applied (`view.sprite_sampling.y`,
// 0 for none): surfaces facing up at the ground's height.
fn prototype_roughness(roughness: f32, normal: vec3<f32>, at: vec3<f32>) -> f32 {
    let floor_roughness = view.sprite_sampling.y;
    if floor_roughness > 0.0 && normal.z > 0.9 && abs(at.z) < 0.12 {
        return floor_roughness;
    }
    return roughness;
}

// Pixels between the normals averaged around a pixel, in pixels of the rays, and how far each way: 3 × 3 of them.
const NORMAL_SPACING: f32 = 2.0;
// The most the normals' spread around a pixel adds to GGX's alpha squared (Kaplanyan, Hill et al., "Filtering
// Distributions of Normals for Shading Antialiasing", 2016).
const MAX_SPREAD_ALPHA_SQUARED: f32 = 0.18;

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
            let other = octahedral_decode(textureLoad(normal_target, there, 0).rg);
            if dot(other, normal) > 0.7 {
                sum += other;
                count += 1.0;
            }
        }
    }
    let mean = sum / max(count, 1.0);
    let length_squared = dot(mean, mean);
    if length_squared < 1e-4 {
        return Smoothed(normal, roughness);
    }
    let spread = (1.0 - length_squared) / length_squared;
    let alpha_squared = pow(roughness, 4.0) + min(2.0 * spread, MAX_SPREAD_ALPHA_SQUARED);
    return Smoothed(mean * inverseSqrt(length_squared), sqrt(sqrt(alpha_squared)));
}

// Interleaved gradient noise of `position`, moved by `frame`.
fn reflection_noise(position: vec2<f32>, frame: u32) -> f32 {
    let moved = position + 5.588238 * f32(frame % 64u);
    return fract(52.9829189 * fract(dot(moved, vec2<f32>(0.06711056, 0.00583715))));
}
