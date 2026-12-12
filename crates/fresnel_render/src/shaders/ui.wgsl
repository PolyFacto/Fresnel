// An interface's triangles over the window (`ui_pass.rs`): positions in points, colors sRGB-encoded and
// premultiplied by alpha, multiplied by their texture's. As the interface's library expects, colors are multiplied
// while sRGB-encoded; into an sRGB surface, the result is decoded for the hardware to encode it again
// (`fragment_main`), into another, written as it is (`fragment_encoded`). Needs `dither.wgsl` (sRGB transfer).

struct Screen {
    // The window's size, in points.
    size_points: vec2<f32>,
}

@group(0) @binding(0) var<uniform> screen: Screen;
@group(1) @binding(0) var image: texture_2d<f32>;
@group(1) @binding(1) var image_sampler: sampler;

struct VertexInput {
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    // sRGB-encoded, premultiplied.
    @location(2) color: vec4<f32>,
}

struct VertexOutput {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
}

@vertex
fn vertex_main(vertex: VertexInput) -> VertexOutput {
    // Points from the top-left corner, y going down, to clip space, y going up.
    let unit = vertex.position / screen.size_points;
    var output: VertexOutput;
    output.clip = vec4<f32>(2.0 * unit.x - 1.0, 1.0 - 2.0 * unit.y, 0.0, 1.0);
    output.uv = vertex.uv;
    output.color = vertex.color;
    return output;
}

// The fragment's color, sRGB-encoded and premultiplied: the vertex color times the texture's, which the GPU
// decoded to linear as it read it.
fn encoded_color(input: VertexOutput) -> vec4<f32> {
    let texel = textureSample(image, image_sampler, input.uv);
    return input.color * vec4<f32>(srgb_encode(texel.rgb), texel.a);
}

// As `encoded_color`, for a texture whose colors are not premultiplied (a sprite's albedo): premultiplied as read.
fn straight_color(input: VertexOutput) -> vec4<f32> {
    let texel = textureSample(image, image_sampler, input.uv);
    return input.color * vec4<f32>(srgb_encode(texel.rgb) * texel.a, texel.a);
}

// Into an sRGB image: decoded for the hardware to encode it again.
fn decoded(color: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(srgb_decode(color.rgb), color.a);
}

@fragment
fn fragment_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return decoded(encoded_color(input));
}

@fragment
fn fragment_encoded(input: VertexOutput) -> @location(0) vec4<f32> {
    return encoded_color(input);
}

@fragment
fn fragment_straight(input: VertexOutput) -> @location(0) vec4<f32> {
    return decoded(straight_color(input));
}

@fragment
fn fragment_straight_encoded(input: VertexOutput) -> @location(0) vec4<f32> {
    return straight_color(input);
}
