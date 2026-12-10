// The G-buffer (`gbuffer.rs`), as the passes after the sprites read it: group 1, texel by texel. Follows
// `octahedral.wgsl`.

@group(1) @binding(0)
var albedo_target: texture_2d<f32>;
@group(1) @binding(1)
var normal_target: texture_2d<f32>;
@group(1) @binding(2)
var orm_target: texture_2d<f32>;
@group(1) @binding(3)
var emission_target: texture_2d<f32>;
@group(1) @binding(4)
var depth_target: texture_depth_2d;

// The depth buffer's value where nothing was drawn (`FAR_DEPTH`).
const FAR_DEPTH: f32 = 1.0;

// What the G-buffer holds of a pixel.
struct Surface {
    // Linear base color.
    albedo: vec3<f32>,
    // World-space unit normal.
    normal: vec3<f32>,
    ambient_occlusion: f32,
    roughness: f32,
    metallic: f32,
    // Emitted light, linear, candelas per square meter.
    emission: vec3<f32>,
}

// The depth buffer's value at `pixel`: from 0, nearest, to `FAR_DEPTH`, where nothing was drawn.
fn load_depth(pixel: vec2<i32>) -> f32 {
    return textureLoad(depth_target, pixel, 0);
}

// How far what `pixel` shows moved on the screen since the previous frame, in fractions of the screen, y going
// down: zero where nothing was drawn.
fn load_motion(pixel: vec2<i32>) -> vec2<f32> {
    return textureLoad(normal_target, pixel, 0).ba;
}

// The world-space unit normal of what `pixel` shows.
fn load_normal(pixel: vec2<i32>) -> vec3<f32> {
    return octahedral_decode(textureLoad(normal_target, pixel, 0).rg);
}

// The stored thickness of what `pixel` shows (`thickness.wgsl`).
fn load_thickness(pixel: vec2<i32>) -> f32 {
    return textureLoad(orm_target, pixel, 0).a;
}

// The surface seen at `pixel`.
fn load_surface(pixel: vec2<i32>) -> Surface {
    let orm = textureLoad(orm_target, pixel, 0).rgb;
    return Surface(
        textureLoad(albedo_target, pixel, 0).rgb,
        load_normal(pixel),
        orm.r,
        orm.g,
        orm.b,
        textureLoad(emission_target, pixel, 0).rgb,
    );
}
