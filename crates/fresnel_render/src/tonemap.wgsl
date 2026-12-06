// Tonemapping: brings the HDR image of the frame back to the range of the screen, with the
// Khronos PBR Neutral tonemapper, without its toe (see `hdr.rs`).

// The HDR image of the frame, as large as the output: each pixel of the output reads its own.
@group(0) @binding(0) var scene: texture_2d<f32>;

// The peak channel below which a colour is kept as it is: the one of the Khronos specification,
// 0.8 minus the 0.04 its toe removes.
const START_COMPRESSION: f32 = 0.76;
// How much the colours compressed are mixed towards white, as they grow brighter.
const DESATURATION: f32 = 0.15;

// A triangle that covers the whole output: its corners are (-1, -1), (3, -1) and (-1, 3) in
// clip space, for the vertices 0, 1 and 2.
@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
}

// The Khronos PBR Neutral tonemapper, without its toe: the colours whose brightest channel is
// below `START_COMPRESSION` are kept as they are, and the brighter ones are compressed towards
// 1, never reaching it, keeping their hue and fading towards white.
fn pbr_neutral(color: vec3<f32>) -> vec3<f32> {
    let peak = max(color.r, max(color.g, color.b));
    if peak < START_COMPRESSION {
        return color;
    }
    let shoulder = 1.0 - START_COMPRESSION;
    let new_peak = 1.0 - shoulder * shoulder / (peak + shoulder - START_COMPRESSION);
    let compressed = color * (new_peak / peak);
    let fade = 1.0 - 1.0 / (DESATURATION * (peak - new_peak) + 1.0);
    return mix(compressed, vec3<f32>(new_peak), fade);
}

@fragment
fn fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let color = textureLoad(scene, vec2<i32>(position.xy), 0).rgb;
    return vec4<f32>(pbr_neutral(color), 1.0);
}
