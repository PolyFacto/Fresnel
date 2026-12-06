// The screen-space reflections (`reflections.rs`): from each smooth opaque pixel, a ray reflected
// by its normal steps through the depth buffer, and the pixel reflects the lit image where the
// ray meets a surface. The vertex shaders that cover the target, `fullscreen.wgsl`, the mapping
// of the depths, `depth.wgsl`, and the PBR model, `pbr.wgsl`, are put before this source.
//
// The camera is orthographic: a ray that is straight in the space of the camera is straight on
// the screen too, its depth changing evenly along it. The ray is stepped on the target, in
// pixels, from the pixel and its depth, without going back to the space of the camera.

// The frame: `ReflectionUniform` in `reflections.rs`.
struct Reflection {
    // Turns a direction of the space of the camera, in tiles, into the pixels across and down the
    // target, and the depth, in tiles, it moves by.
    to_pixel: mat3x3<f32>,
    // The size of the target, in pixels.
    size: vec2<f32>,
    // The last mip level of the lit image.
    last_level: f32,
}

@group(0) @binding(0) var<uniform> ambient: Ambient;
// The buffers of the lighting, as in `lighting.wgsl`.
@group(0) @binding(1) var albedo_buffer: texture_2d<f32>;
@group(0) @binding(2) var normal_buffer: texture_2d<f32>;
@group(0) @binding(3) var orm_buffer: texture_2d<f32>;
@group(0) @binding(4) var depth_buffer: texture_depth_2d;
@group(0) @binding(5) var<uniform> reflection: Reflection;
// The lit image of the opaque pixels and of the background, with its mip levels, each half the
// size of the one before. The pass that makes the mip levels reads each one from the one before
// through this binding too.
@group(0) @binding(6) var lit_image: texture_2d<f32>;
@group(0) @binding(7) var linear_clamp: sampler;

// How far a ray goes, in tiles: a room of a few tiles across reflects in the floor.
const RAY_TILES: f32 = 8.0;
// How many steps a ray takes, at most, before it is refined.
const RAY_STEPS: u32 = 32u;
// How many times the step where a ray met a surface is halved, to find where it met it.
const REFINE_STEPS: u32 = 6u;
// How thick a surface of the depth buffer is taken to be, behind its front, in tiles: a ray that
// passes further behind it goes on, behind the object.
const THICKNESS_TILES: f32 = 0.5;
// How far behind a surface a ray must go to meet it, in tiles: the depth of a surface and the
// normal of its normal map do not quite agree, and a ray would otherwise meet the surface it
// leaves.
const DEPTH_BIAS_TILES: f32 = 0.02;
// The roughness up to which a pixel reflects what its ray meets fully, and the one from which it
// reflects only the ambient light: a rougher pixel casts no ray.
const SMOOTH_UP_TO: f32 = 0.4;
const ROUGH_FROM: f32 = 0.6;
// The component towards the camera of its mirror direction from which a pixel reflects only the
// ambient light: the ray would meet the backs of the surfaces, which the depth buffer does not
// hold.
const TOWARDS_CAMERA_FADE: f32 = 0.5;
// The cosine between a ray and the normal of the surface it meets, facing it, below which the
// reflection fades to the ambient light. A surface met from behind, which the screen does not
// show, is not reflected: such as the sprite a ray leaves, where its normal map turns it away
// from the plane of its depths.
const MET_FACING_FADE: f32 = 0.1;
// The part of the smaller side of the target, along its edges, over which the reflections fade
// to the ambient light, so that they do not stop at a hard edge.
const EDGE_FADE: f32 = 0.1;
// The last part of the length of a ray over which the reflections fade to the ambient light.
const DISTANCE_FADE: f32 = 0.25;
// How much wider than the roughness squared a reflection is blurred, along the ray: the cone of
// the GGX lobe, whose width grows with the square of the roughness.
const CONE_WIDTH: f32 = 2.0;
// What `trace` gives for a ray that meets nothing: no length along it.
const NO_HIT: f32 = -1.0;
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

// The depth of the surface the depth buffer holds at the target position `pixel`, in tiles from
// the depth of the camera, or `NOTHING` where no opaque pixel is.
fn surface_depth(pixel: vec2<f32>) -> f32 {
    let last = vec2<i32>(reflection.size) - 1;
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

// How far a ray from `start` along `direction`, in pixels and depth per tile, goes on the target,
// in tiles: `RAY_TILES`, or less where it leaves the target.
fn ray_length(start: vec2<f32>, direction: vec2<f32>) -> f32 {
    var reach = RAY_TILES;
    for (var axis = 0; axis < 2; axis++) {
        if direction[axis] > 0.0 {
            reach = min(reach, (reflection.size[axis] - start[axis]) / direction[axis]);
        } else if direction[axis] < 0.0 {
            reach = min(reach, -start[axis] / direction[axis]);
        }
    }
    return reach;
}

// How far, in tiles, the ray from `start` along `direction`, in pixels and depth per tile, goes
// before it meets a surface of the depth buffer, or `NO_HIT` if it meets none. `jitter`,
// from 0 to 1, moves its steps back by part of a step.
fn trace(start: vec3<f32>, direction: vec3<f32>, jitter: f32) -> f32 {
    let step = ray_length(start.xy, direction.xy) / f32(RAY_STEPS);
    // A step goes as deep as it goes: a thinner surface would let it through.
    let thickness = THICKNESS_TILES + abs(direction.z) * step;
    var before = 0.0;
    for (var i = 1u; i <= RAY_STEPS; i++) {
        let along = (f32(i) - jitter) * step;
        let depth = behind(start + direction * along);
        if depth > DEPTH_BIAS_TILES && depth < thickness {
            var front = before;
            var back = along;
            for (var j = 0u; j < REFINE_STEPS; j++) {
                let middle = 0.5 * (front + back);
                if behind(start + direction * middle) > DEPTH_BIAS_TILES {
                    back = middle;
                } else {
                    front = middle;
                }
            }
            return back;
        }
        before = along;
    }
    return NO_HIT;
}

// Lights each pixel of the target: the lit image, where the light of the ambient light from the
// mirror direction of each smooth opaque pixel is replaced by what its ray meets, blurred by its
// roughness, and faded back to it where the ray says little.
@fragment
fn reflect_pixels(in: Covered) -> @location(0) vec4<f32> {
    let position = in.position;
    let texel = vec2<i32>(position.xy);
    let lit = textureLoad(lit_image, texel, 0);
    let albedo = textureLoad(albedo_buffer, texel, 0);
    // The background reflects nothing.
    if albedo.a == 0.0 {
        return lit;
    }
    let orm = textureLoad(orm_buffer, texel, 0).rgb;
    let roughness = orm.g;
    let smooth_weight = 1.0 - smoothstep(SMOOTH_UP_TO, ROUGH_FROM, roughness);
    if smooth_weight <= 0.0 {
        return lit;
    }
    let normal = decode_normal(textureLoad(normal_buffer, texel, 0).rgb);
    let mirror = reflect(-TOWARDS_CAMERA, normal);
    let away_weight = 1.0 - smoothstep(0.0, TOWARDS_CAMERA_FADE, mirror.z);
    if away_weight <= 0.0 {
        return lit;
    }
    let depth = depth_from_buffer(textureLoad(depth_buffer, texel, 0));
    let start = vec3<f32>(position.xy, depth);
    let direction = reflection.to_pixel * mirror;
    let along = trace(start, direction, interleaved_noise(position.xy));
    if along == NO_HIT {
        return lit;
    }
    let met = start.xy + direction.xy * along;
    let met_texel = clamp(vec2<i32>(met), vec2<i32>(0), vec2<i32>(reflection.size) - 1);
    let met_normal = decode_normal(textureLoad(normal_buffer, met_texel, 0).rgb);
    let facing_weight = saturate(-dot(met_normal, mirror) / MET_FACING_FADE);
    let to_edge = min(met, reflection.size - met);
    let edge = min(to_edge.x, to_edge.y) / (EDGE_FADE * min(reflection.size.x, reflection.size.y));
    let edge_weight = smoothstep(0.0, 1.0, edge);
    let distance_weight = 1.0 - smoothstep(1.0 - DISTANCE_FADE, 1.0, along / RAY_TILES);
    let weight = smooth_weight * away_weight * facing_weight * edge_weight * distance_weight;
    // Not even sampled: an infinite light seen through a weight of 0 would give a NaN.
    if weight <= 0.0 {
        return lit;
    }
    // The cone of the reflection, as wide on the screen as the ray is long times the width of the
    // lobe: the mip level whose texels are that wide.
    let width = length(direction.xy * along) * CONE_WIDTH * roughness * roughness;
    let level = clamp(log2(max(width, 1.0)), 0.0, reflection.last_level);
    let seen = textureSampleLevel(lit_image, linear_clamp, met / reflection.size, level).rgb;
    let share = mirror_share(albedo.rgb, normal, orm) * orm.r;
    let replaced = mirror_ambient(ambient, normal, roughness);
    return vec4<f32>(lit.rgb + share * weight * (seen - replaced), lit.a);
}

// A mip level of the lit image, from the level before it, about twice its size: each texel the
// mean of the four it covers, by one linear sample at their common corner, or close to it where
// the level before has an odd side.
@fragment
fn halve(in: Covered) -> @location(0) vec4<f32> {
    return textureSampleLevel(lit_image, linear_clamp, in.uv, 0.0);
}
