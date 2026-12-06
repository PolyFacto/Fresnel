// Tonemapping: brings the HDR image of the frame back to the range of the screen, with the
// Khronos PBR Neutral tonemapper (see `hdr.rs`). The vertex shader that covers the output is
// `fullscreen.wgsl`, put before this source.

// The HDR image of the frame, as large as the output: each pixel of the output reads its own.
@group(0) @binding(0) var scene: texture_2d<f32>;

// The reflection the PBR lighting adds to every surface that is not metallic, 4%, which the toe
// removes from the colours, so that a surface lit by a white light of intensity 1 is shown in
// the colour of its image.
const TOE_OFFSET: f32 = 0.04;
// Below this darkest channel, the offset removed fades out smoothly, down to 0 for black: twice
// the offset, where the curve `x - x² / (4 * TOE_OFFSET)` meets it.
const TOE_END: f32 = 2.0 * TOE_OFFSET;
// The peak channel below which a colour, after the toe, is kept as it is: 0.8 minus the offset of
// the toe, as in the Khronos specification.
const START_COMPRESSION: f32 = 0.8 - TOE_OFFSET;
// How much the colours compressed are mixed towards white, as they grow brighter.
const DESATURATION: f32 = 0.15;

// The Khronos PBR Neutral tonemapper: the toe removes the reflection of the PBR lighting, the
// colours whose brightest channel is then below `START_COMPRESSION` are kept as they are, and the
// brighter ones are compressed towards 1, never reaching it, keeping their hue and fading towards
// white.
fn pbr_neutral(hdr: vec3<f32>) -> vec3<f32> {
    let darkest = min(hdr.r, min(hdr.g, hdr.b));
    var offset = TOE_OFFSET;
    if darkest < TOE_END {
        offset = darkest - darkest * darkest / (4.0 * TOE_OFFSET);
    }
    let color = hdr - offset;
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
