// What the screen-space reflections' shaders share (`reflection_pass.rs`, ADR 0084): their settings, and which
// surfaces reflect the screen. Follows `view.wgsl` and `gbuffer.wgsl`.

// `GpuReflectionSettings` in `reflection_pass.rs`.
struct ReflectionSettings {
    // Screen pixels along each side of a pixel of the rays: 1 or 2.
    scale: u32,
    // Depths read along a ray.
    steps: u32,
    // Meters a ray goes.
    reach_m: f32,
    // Meters behind its front a surface of unknown thickness is taken to fill (`Shadows::thickness_m`).
    thickness_m: f32,
    // Screen pixels a meter across the screen spans.
    pixels_per_meter: f32,
    // What brings the light buffer the previous frame left under this frame's exposure: this frame's exposure over
    // the previous one's; 0 while the light buffer holds no previous frame, and no ray finds anything.
    light_scale: f32,
}

// Where the reflections' settings are bound, after the view and the G-buffer, then the images a pass reads.
@group(2) @binding(0)
var<uniform> reflection: ReflectionSettings;

// The least roughness a surface reflects with (`MIN_ROUGHNESS` in `lighting.wgsl`).
const MIN_REFLECTING_ROUGHNESS: f32 = 0.045;
// The roughness from which reflections fade out, and the one from which a surface reflects the ambient light alone:
// its lobe is then so wide that the ambient light stands for it.
const FADE_ROUGHNESS: f32 = 0.4;
const MAX_ROUGHNESS: f32 = 0.6;

// The roughness of what `pixel` shows, as its reflection sees it.
fn reflecting_roughness(pixel: vec2<i32>) -> f32 {
    return max(textureLoad(orm_target, pixel, 0).g, MIN_REFLECTING_ROUGHNESS);
}

// The pixel of the screen the ray of the pixel of the rays `cell` starts from.
fn ray_pixel(cell: vec2<i32>) -> vec2<i32> {
    return vec2<i32>((vec2<f32>(cell) + 0.5) * f32(reflection.scale));
}
