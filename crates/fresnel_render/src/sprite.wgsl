// Draws the sprites: one instance per sprite, each a quad of 4 vertices in a triangle strip.

// How the reference pixels around the camera map to the pixels of the target: `View` in
// `view.rs`.
struct View {
    // The target pixel of the screen position (0, 0).
    origin_px: vec2<f32>,
    // Clip space units per target pixel, y up in clip space and down on the target.
    clip_per_px: vec2<f32>,
    // Target pixels per reference pixel.
    scale: f32,
}

// A sprite: `SpriteInstance` in `batch.rs`.
struct Instance {
    // The screen position of the top left corner of the image, in reference pixels.
    @location(0) origin: vec2<f32>,
    // The size of the image on the screen, in reference pixels.
    @location(1) size: vec2<f32>,
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

// Added before rounding down, to round to the nearest whole pixel.
const HALF_PIXEL: f32 = 0.5;
// The clip space position of the top left corner of the target.
const CLIP_TOP_LEFT: vec2<f32> = vec2<f32>(-1.0, 1.0);

@group(0) @binding(0) var<uniform> view: View;
@group(1) @binding(0) var image: texture_2d<f32>;
@group(1) @binding(1) var image_sampler: sampler;

@vertex
fn vertex(@builtin(vertex_index) index: u32, instance: Instance) -> VertexOutput {
    // The corners of the strip: (0, 0), (1, 0), (0, 1), (1, 1).
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    // The top left corner is rounded to a whole target pixel, so that a sprite at a scale of 1
    // covers whole pixels and is not blurred by the filtering.
    let top_left = floor(instance.origin * view.scale + view.origin_px + HALF_PIXEL);
    let pixel = top_left + corner * instance.size * view.scale;
    var out: VertexOutput;
    out.position = vec4<f32>(pixel * view.clip_per_px + CLIP_TOP_LEFT, 0.0, 1.0);
    out.uv = corner;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    return textureSample(image, image_sampler, in.uv);
}
