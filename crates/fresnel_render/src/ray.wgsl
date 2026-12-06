// The rays that step through the depth buffer, shared by the shadows of the dynamic lights
// (`lights.wgsl`) and the screen-space reflections (`reflections.wgsl`). It is put after the
// mapping of the depths, `depth.wgsl`, in the source of their shaders (`SPRITE_SHADER` in
// `pass.rs`, `LIGHTING_SHADER` in `lighting.rs` and `REFLECTION_SHADER` in `reflections.rs`).
//
// The camera is orthographic: a ray that is straight in the space of the camera is straight on
// the screen too, its depth changing evenly along it. A ray is stepped on the target, in pixels,
// from a pixel and its depth, in tiles from the depth of the camera, without going back to the
// space of the camera.

// The depth buffer of the opaque pass, at the same binding in the bind groups of every shader
// that reads it.
@group(0) @binding(4) var depth_buffer: texture_depth_2d;

// The depth of the pixels no opaque pixel covers: behind everything, so that no ray meets them.
const NOTHING: f32 = -1.0e30;
// The interleaved gradient noise of Jimenez (2014), which spreads the starts of the rays of
// neighbouring pixels evenly within a step, so that the steps do not show as bands.
const NOISE_PIXEL: vec2<f32> = vec2<f32>(0.06711056, 0.00583715);
const NOISE_SCALE: f32 = 52.9829189;

// A number from 0 to 1 for the pixel at `pixel`, spread evenly among its neighbours.
fn interleaved_noise(pixel: vec2<f32>) -> f32 {
    return fract(NOISE_SCALE * fract(dot(pixel, NOISE_PIXEL)));
}

// The size of the target, in pixels: the size of the depth buffer.
fn target_size() -> vec2<f32> {
    return vec2<f32>(textureDimensions(depth_buffer));
}

// The depth of the surface the depth buffer holds at the target position `pixel`, in tiles from
// the depth of the camera, or `NOTHING` where no opaque pixel is.
fn surface_depth(pixel: vec2<f32>) -> f32 {
    let last = vec2<i32>(textureDimensions(depth_buffer)) - 1;
    let texel = clamp(vec2<i32>(floor(pixel)), vec2<i32>(0), last);
    let value = textureLoad(depth_buffer, texel, 0);
    if value <= 0.0 {
        return NOTHING;
    }
    return depth_from_buffer(value);
}

// How far behind the surface of the depth buffer the point `point` of a ray is, in tiles: the
// target position, then the depth. Negative in front of it.
fn behind(point: vec3<f32>) -> f32 {
    return surface_depth(point.xy) - point.z;
}

// How far a ray from `start` along `direction`, in pixels per tile, goes on the target, in tiles:
// `tiles`, or less where it leaves the target.
fn ray_length(start: vec2<f32>, direction: vec2<f32>, tiles: f32) -> f32 {
    let size = target_size();
    var reach = tiles;
    for (var axis = 0; axis < 2; axis++) {
        if direction[axis] > 0.0 {
            reach = min(reach, (size[axis] - start[axis]) / direction[axis]);
        } else if direction[axis] < 0.0 {
            reach = min(reach, -start[axis] / direction[axis]);
        }
    }
    return reach;
}
