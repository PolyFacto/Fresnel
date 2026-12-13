// The grading of the exposed light, before the tonemapper, as Blender's compositor nodes do it (`post_process.rs`,
// ADR 0080): the vignette, the white balance, the lift, gamma and gain, the saturation. Follows `filters.wgsl` and
// `dither.wgsl`.

// `GpuGrading` in `post_process/grading.rs`.
struct Grading {
    // Blender's Color Balance in White Point mode: what multiplies a linear color.
    white_balance: mat3x3<f32>,
    // Blender's Color Balance in Lift/Gamma/Gain mode: what multiplies the sRGB encoding, per channel.
    balance_slope: vec3<f32>,
    // How colorful the picture is: 0 grey, 1 as lit.
    saturation: f32,
    // What is then added to the sRGB encoding, per channel.
    balance_offset: vec3<f32>,
    // How the vignette falls off: the square of the tangent of the angle the corners are seen at; 0 for none.
    vignette: f32,
    // The power the decoded color is raised to, per channel: 1 / gamma.
    balance_power: vec3<f32>,
}

// The share of its light a lens' image keeps at `from_center`, a position from the image's center where the
// corners lie at a distance of 1: the fourth power of the cosine of the angle it is seen at.
fn vignette(grading: Grading, from_center: vec2<f32>) -> f32 {
    let spread = 1.0 + dot(from_center, from_center) * grading.vignette;
    return 1.0 / (spread * spread);
}

// The linear `color` through the lift, gamma and gain, as Blender's node: on the sRGB encoding (extended above 1),
// negative values taken as 0.
fn color_balance(grading: Grading, color: vec3<f32>) -> vec3<f32> {
    let balanced = srgb_encode(max(color, vec3<f32>(0.0))) * grading.balance_slope + grading.balance_offset;
    return pow(srgb_decode(max(balanced, vec3<f32>(0.0))), grading.balance_power);
}

// The linear `color` graded, at `from_center` (see `vignette`).
fn grade(grading: Grading, color: vec3<f32>, from_center: vec2<f32>) -> vec3<f32> {
    let balanced = grading.white_balance * (color * vignette(grading, from_center));
    let graded = color_balance(grading, balanced);
    // Saturation as Blender's RGB to BW and Mix nodes, unclamped; then no channel below 0.
    return max(mix(vec3<f32>(luminance(graded)), graded, grading.saturation), vec3<f32>(0.0));
}
