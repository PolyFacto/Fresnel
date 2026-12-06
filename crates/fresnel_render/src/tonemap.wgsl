// Tonemapping: brings the HDR image of the frame back to the range of the screen, with the
// Khronos PBR Neutral tonemapper (see `hdr.rs`), and applies the post-processing effects around
// it, in their order: the exposure, the bloom and the colour grading before it, the vignette
// after it. The settings (`post.wgsl`) and the vertex shaders that cover the output
// (`fullscreen.wgsl`) are put before this source.

// The HDR image of the frame, as large as the output: each pixel of the output reads its own.
@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var<uniform> post: Post;
// The bloom, half the size of the output (`bloom.rs`), when it is turned on.
@group(0) @binding(2) var bloom: texture_2d<f32>;
@group(0) @binding(3) var linear_clamp: sampler;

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

// The middle grey the contrast turns the colours around, in linear values.
const MIDDLE_GREY: f32 = 0.18;
// The smallest value the contrast raises to its power: a power of 0 would leave 0 undefined.
const SMALLEST_VALUE: f32 = 1e-10;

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

// The colour grading of an HDR colour, in its order: the white balance and the colour filter,
// the contrast around the middle grey, as in a logarithmic space, the saturation, then the gain,
// the lift and the gamma.
fn grade(hdr: vec3<f32>) -> vec3<f32> {
    var color = post.balance * hdr;
    color = MIDDLE_GREY * pow(max(color, vec3<f32>(SMALLEST_VALUE)) / MIDDLE_GREY,
        vec3<f32>(post.contrast));
    let grey = vec3<f32>(luminance(color));
    color = max(grey + (color - grey) * post.saturation, vec3<f32>(0.0));
    color = max(color * post.gain.rgb + post.lift.rgb, vec3<f32>(0.0));
    return pow(color, post.inverse_gamma.rgb);
}

// The vignette over a colour tonemapped at `uv`: the edges fade towards its colour, more in the
// corners, as in Unity.
fn vignette(color: vec3<f32>, uv: vec2<f32>) -> vec3<f32> {
    let distance = abs(uv - 0.5) * post.vignette_reach;
    let falloff = pow(saturate(1.0 - dot(distance, distance)), post.vignette_power);
    return color * mix(post.vignette_color.rgb, vec3<f32>(1.0), falloff);
}

@fragment
fn fragment(covered: Covered) -> @location(0) vec4<f32> {
    var color = textureLoad(scene, vec2<i32>(covered.position.xy), 0).rgb;
    if (post.flags & FLAG_EXPOSURE) != 0u {
        color *= post.exposure;
    }
    if (post.flags & FLAG_BLOOM) != 0u {
        color += textureSampleLevel(bloom, linear_clamp, covered.uv, 0.0).rgb * post.bloom.rgb;
    }
    // A pixel beyond the largest half float, infinite in the HDR target or made so by the
    // exposure, is shown as the largest half float is: infinite, it would make the grading and the
    // compression compute `inf - inf` and `inf * 0`, values that are not numbers, drawn black.
    color = min(color, vec3<f32>(HALF_MAX));
    if (post.flags & FLAG_GRADING) != 0u {
        color = grade(color);
    }
    color = pbr_neutral(color);
    if (post.flags & FLAG_VIGNETTE) != 0u {
        color = vignette(color, covered.uv);
    }
    return vec4<f32>(color, 1.0);
}
