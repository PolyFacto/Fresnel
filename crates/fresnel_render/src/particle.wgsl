// Draws the particles: one instance per particle, each a quad of 4 vertices in a triangle strip,
// facing the camera, centred on the projection of its world position and turned around it.
//
// The particles are drawn in the transparency pass only, among the semi-transparent pixels of the
// sprites, blended over what is behind them by the pipeline of their group: by their opacity, or
// added to it. They are unlit: the image is multiplied by the colour of the particle, which can go
// above 1 in the HDR target.
//
// Every pixel of a particle has the depth of its position, a plane facing the camera: the depth
// is written by the vertex shader, the same at the 4 corners, and compared with the depth buffer
// of the opaque pass without being written, so that an opaque pixel in front hides it. The depth
// is brought into the range of the buffer as the one of the sprites (`buffer_depth`, in
// `depth.wgsl`, which is put before this source).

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

// A particle: `ParticleInstance` in `particle_batch.rs`.
struct Instance {
    // The screen position of the centre of the image, in reference pixels.
    @location(0) centre: vec2<f32>,
    // Half the width and half the height of the image on the screen, in reference pixels.
    @location(1) half_size: vec2<f32>,
    // The depth of the particle, which grows towards the camera, in tiles from the depth of the
    // camera; then how far the image is turned clockwise on the screen, in radians.
    @location(2) depth_rotation: vec2<f32>,
    // The colour the image is multiplied by, in linear values, then the opacity.
    @location(3) color: vec4<f32>,
    // The region of the image drawn, in texture coordinates: its top left corner, then its bottom
    // right corner.
    @location(4) uv: vec4<f32>,
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // The region of the image drawn, the same for every pixel of the particle.
    @location(1) @interpolate(flat) region: vec4<f32>,
    // The colour of the particle, the same for every pixel of it.
    @location(2) @interpolate(flat) color: vec4<f32>,
}

// Half of a texel: the distance from the edge of a texel to its centre.
const HALF_TEXEL: f32 = 0.5;
// The clip space position of the top left corner of the target.
const CLIP_TOP_LEFT: vec2<f32> = vec2<f32>(-1.0, 1.0);

@group(0) @binding(0) var<uniform> view: View;
@group(1) @binding(0) var image: texture_2d<f32>;
@group(1) @binding(1) var image_sampler: sampler;

@vertex
fn vertex(@builtin(vertex_index) index: u32, instance: Instance) -> VertexOutput {
    // The corners of the strip: (0, 0), (1, 0), (0, 1), (1, 1).
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    // From the centre to the corner, from (-1, -1) at the top left to (1, 1) at the bottom right.
    let offset = (corner * 2.0 - 1.0) * instance.half_size;
    // The y axis of the screen points down: this rotation turns clockwise on the screen.
    let cos_sin = vec2<f32>(cos(instance.depth_rotation.y), sin(instance.depth_rotation.y));
    let turned = vec2<f32>(
        offset.x * cos_sin.x - offset.y * cos_sin.y,
        offset.x * cos_sin.y + offset.y * cos_sin.x,
    );
    // Not rounded to whole target pixels, unlike the sprites: the particles move continuously.
    let pixel = (instance.centre + turned) * view.scale + view.origin_px;
    var out: VertexOutput;
    out.position = vec4<f32>(
        pixel * view.clip_per_px + CLIP_TOP_LEFT,
        buffer_depth(instance.depth_rotation.x),
        1.0,
    );
    out.uv = mix(instance.uv.xy, instance.uv.zw, corner);
    out.region = instance.uv;
    // An opacity out of `0..1` would weigh what is behind by a negative or a larger amount.
    out.color = vec4<f32>(instance.color.rgb, saturate(instance.color.a));
    return out;
}

// Draws every pixel that is not fully transparent: the image, kept half a texel inside its region
// so that the filtering never reads the frames around it, multiplied by the colour.
@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let half_texel = HALF_TEXEL / vec2<f32>(textureDimensions(image));
    let uv = clamp(in.uv, in.region.xy + half_texel, in.region.zw - half_texel);
    let color = textureSample(image, image_sampler, uv) * in.color;
    if color.a <= 0.0 {
        discard;
    }
    return color;
}
