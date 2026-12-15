// What the screen-space reflections' shaders share (`reflection_pass.rs`, ADR 0084): their settings, and which
// surfaces reflect the screen. Follows `view.wgsl` and `gbuffer.wgsl`.

// `GpuReflectionSettings` in `reflection_pass.rs`.
struct ReflectionSettings {
    // Screen pixels along each side of a pixel of the rays: 1 or 2.
    scale: u32,
    // The most depths read along a ray.
    steps: u32,
    // Meters a ray goes.
    reach_m: f32,
    // Meters behind its front a surface is taken to fill where the G-buffer holds no thickness
    // (`Shadows::thickness_m`).
    thickness_m: f32,
    // Screen pixels a meter across the screen spans.
    pixels_per_meter: f32,
    // What brings the light buffer the previous frame left under this frame's exposure: this frame's exposure over
    // the previous one's; 0 while the light buffer holds no previous frame, and no ray finds anything.
    light_scale: f32,
    // How much of a reflection found is laid, from 0 to 1 (`FramePostProcess::reflection_intensity`).
    intensity: f32,
    // The roughness from which a surface reflects the ambient light alone: its lobe is then taken as so wide that
    // the ambient light stands for it (`FramePostProcess::reflection_max_roughness`).
    max_roughness: f32,
}

// Where the reflections' settings are bound, after the view and the G-buffer, then the images a pass reads.
@group(2) @binding(0)
var<uniform> reflection: ReflectionSettings;

// The least roughness a surface reflects with (`MIN_ROUGHNESS` in `lighting.wgsl`).
const MIN_REFLECTING_ROUGHNESS: f32 = 0.045;
// How far under the settings' `max_roughness` reflections start to fade out (`Reflections::FADE_SPAN`).
const FADE_SPAN: f32 = 0.2;

// The roughness of what `pixel` shows, as its reflection sees it.
fn reflecting_roughness(pixel: vec2<i32>) -> f32 {
    return max(textureLoad(orm_target, pixel, 0).g, MIN_REFLECTING_ROUGHNESS);
}

// The pixel of the screen the ray of the pixel of the rays `cell` starts from.
fn ray_pixel(cell: vec2<i32>) -> vec2<i32> {
    return vec2<i32>((vec2<f32>(cell) + 0.5) * f32(reflection.scale));
}
