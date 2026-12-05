// Draws the lines over the sprites: one instance per line, each a quad of 4 vertices in a
// triangle strip, as wide as `LINE_WIDTH_PX` across the line.
//
// The quad goes half its width past each end of the line, so that two lines that meet at a
// corner leave no notch in it. The lines have no depth: they are drawn over everything, in the
// order they were given, blended over what is behind them.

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

// A line: `LineInstance` in `lines.rs`.
struct Instance {
    // The screen position of the start of the line, in reference pixels.
    @location(0) start: vec2<f32>,
    // The screen position of the end of the line, in reference pixels.
    @location(1) end: vec2<f32>,
    // The colour of the line, in linear values, and its opacity.
    @location(2) color: vec4<f32>,
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
}

// The width of a line, in reference pixels.
const LINE_WIDTH_PX: f32 = 2.0;
// The width of a line at least, in target pixels, so that it never vanishes on a small screen.
const MIN_LINE_WIDTH_PX: f32 = 1.0;
// The clip space position of the top left corner of the target.
const CLIP_TOP_LEFT: vec2<f32> = vec2<f32>(-1.0, 1.0);

@group(0) @binding(0) var<uniform> view: View;

@vertex
fn vertex(@builtin(vertex_index) index: u32, instance: Instance) -> VertexOutput {
    // The corners of the strip: (0, 0), (1, 0), (0, 1), (1, 1); `x` along the line, from its
    // start to its end, and `y` across it.
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    let start_px = instance.start * view.scale + view.origin_px;
    let end_px = instance.end * view.scale + view.origin_px;
    let line = end_px - start_px;
    let line_length = length(line);
    // A line of no length is drawn as a square, along `x`.
    let along = select(vec2<f32>(1.0, 0.0), line / line_length, line_length > 0.0);
    let across = vec2<f32>(-along.y, along.x);
    let half_width = max(LINE_WIDTH_PX * view.scale, MIN_LINE_WIDTH_PX) / 2.0;
    let on_line = mix(start_px - along * half_width, end_px + along * half_width, corner.x);
    let pixel = on_line + across * half_width * (corner.y * 2.0 - 1.0);
    var out: VertexOutput;
    out.position = vec4<f32>(pixel * view.clip_per_px + CLIP_TOP_LEFT, 0.0, 1.0);
    out.color = instance.color;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    return in.color;
}
