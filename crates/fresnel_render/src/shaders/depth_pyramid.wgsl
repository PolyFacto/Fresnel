// The depth pyramid (`depth_pyramid.rs`, ADR 0084): the G-buffer's depth brought down level after level, each texel
// keeping the nearest depth of the texels of the finer level it stands for. A reflection's ray crosses in one stride
// a square it stays in front of. Follows `screen_triangle.wgsl`.

// The G-buffer's depth, which the first level is brought down from.
@group(0) @binding(0)
var depth_source: texture_depth_2d;
// The level before, which every other level is brought down from.
@group(0) @binding(1)
var level_source: texture_2d<f32>;

// The depth nothing is nearer than: the depth buffer's where nothing was drawn (`FAR_DEPTH`).
const FARTHEST: f32 = 1.0;

// Texels of a finer level of `finer` texels that a texel of the next stands for, along each side: two, and a third
// where the finer level's side is odd, which halving rounds down. The last texel of a side then holds the odd
// one out; the others hold one texel of their neighbor, which only makes them nearer.
fn texels_stood_for(finer: vec2<u32>) -> vec2<i32> {
    return vec2<i32>(2) + vec2<i32>(finer & vec2<u32>(1u));
}

@fragment
fn first_level(@builtin(position) position: vec4<f32>) -> @location(0) f32 {
    let size = textureDimensions(depth_source);
    let last = vec2<i32>(size) - 1;
    let first = vec2<i32>(position.xy) * 2;
    let count = texels_stood_for(size);
    var nearest = FARTHEST;
    for (var y = 0; y < count.y; y += 1) {
        for (var x = 0; x < count.x; x += 1) {
            nearest = min(nearest, textureLoad(depth_source, min(first + vec2<i32>(x, y), last), 0));
        }
    }
    return nearest;
}

@fragment
fn next_level(@builtin(position) position: vec4<f32>) -> @location(0) f32 {
    let size = textureDimensions(level_source);
    let last = vec2<i32>(size) - 1;
    let first = vec2<i32>(position.xy) * 2;
    let count = texels_stood_for(size);
    var nearest = FARTHEST;
    for (var y = 0; y < count.y; y += 1) {
        for (var x = 0; x < count.x; x += 1) {
            nearest = min(nearest, textureLoad(level_source, min(first + vec2<i32>(x, y), last), 0).r);
        }
    }
    return nearest;
}
