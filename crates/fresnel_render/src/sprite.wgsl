// Draws the sprites: one instance per sprite, each a quad of 4 vertices in a triangle strip.
//
// The sprites are drawn twice. The opaque pass draws their opaque pixels, which the depth buffer
// puts in front of each other (`opaque`). The transparency pass then draws their
// semi-transparent pixels, back to front, blended over what is behind them (`transparent`).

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
    // The depth of the sprite in the depth buffer, from 0 at the back to 1 at the front.
    @location(2) depth: f32,
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

// Added before rounding down, to round to the nearest whole pixel.
const HALF_PIXEL: f32 = 0.5;
// The clip space position of the top left corner of the target.
const CLIP_TOP_LEFT: vec2<f32> = vec2<f32>(-1.0, 1.0);
// Half of one step of an 8-bit alpha: the filtering of whole steps can round by less.
const HALF_ALPHA_STEP: f32 = 0.5 / 255.0;
// A pixel at least this opaque is opaque: drawn by the opaque pass, into the depth buffer.
const OPAQUE_ALPHA: f32 = 1.0 - HALF_ALPHA_STEP;
// A pixel less opaque than this one is fully transparent: neither pass draws it.
const VISIBLE_ALPHA: f32 = HALF_ALPHA_STEP;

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
    out.position = vec4<f32>(pixel * view.clip_per_px + CLIP_TOP_LEFT, instance.depth, 1.0);
    out.uv = corner;
    return out;
}

// The opaque pass: draws the opaque pixels only.
@fragment
fn opaque(in: VertexOutput) -> @location(0) vec4<f32> {
    let color = textureSample(image, image_sampler, in.uv);
    if color.a < OPAQUE_ALPHA {
        discard;
    }
    return color;
}

// The transparency pass: draws the semi-transparent pixels only, the opaque ones being drawn
// already.
@fragment
fn transparent(in: VertexOutput) -> @location(0) vec4<f32> {
    let color = textureSample(image, image_sampler, in.uv);
    if color.a >= OPAQUE_ALPHA || color.a < VISIBLE_ALPHA {
        discard;
    }
    return color;
}
