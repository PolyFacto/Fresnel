// Draws the sprites: one instance per sprite, each a quad of 4 vertices in a triangle strip.
//
// The sprites are drawn twice. The opaque pass draws their opaque pixels, which the depth buffer
// puts in front of each other, into the buffers of the lighting, which the lighting pass then
// lights (`opaque`, and `lighting.wgsl`). The transparency pass then draws their
// semi-transparent pixels, back to front, lit as they are drawn by the same PBR model, and
// blended over what is behind them (`transparent`). The PBR model, `pbr.wgsl`, and the dynamic
// lights, `lights.wgsl`, are put before this source.
//
// Each sprite has a normal map and an ORM map, of the size of its image, read at the same place
// (`material.rs`). A sprite without a normal map is drawn with a map of one texel, which holds
// the normal of its orientation, and a sprite without an ORM map with a map of one texel of the
// default values.
//
// A sprite draws a region of its image, the whole image by default. The filtering reads the
// neighbours of each pixel: it is kept inside the region, so that the frames around it in a
// sprite sheet do not bleed into it (`texture_coordinates`).
//
// Each pixel of a sprite has its own depth. Its position and its orientation give it a depth that
// varies only along the height of the screen, linearly: the depth of a flat sprite grows
// downwards, the one of an upright sprite upwards (`Orientation` in `sprite.rs`). It is computed
// at the corners of the quad and interpolated. The fragment shader adds the depth of the depth
// map of the sprite under the pixel (`depth_map.rs`), then brings the sum into the range of the
// depth buffer (`buffer_depth`, in `depth.wgsl`, which is put before this source). A sprite
// without a depth map is drawn with a map of one sample that adds nothing.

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

// A sprite: `SpriteInstance` in `batch.rs`.
struct Instance {
    // The screen position of the top left corner of the image, in reference pixels.
    @location(0) origin: vec2<f32>,
    // The size of the image on the screen, in reference pixels.
    @location(1) size: vec2<f32>,
    // The depth of the pixels, which grows towards the camera, in tiles from the depth of the
    // camera: the depth of the top edge of the image, then how much it grows from one reference
    // pixel to the one below it.
    @location(2) depth: vec2<f32>,
    // The region of the image drawn, in texture coordinates: its top left corner, then its bottom
    // right corner.
    @location(3) uv: vec4<f32>,
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // The depth of the pixel, in tiles from the depth of the camera.
    @location(1) depth: f32,
    // The region of the image drawn, the same for every pixel of the sprite.
    @location(2) @interpolate(flat) region: vec4<f32>,
}

// What the opaque pass writes for each opaque pixel, into the buffers of the lighting.
struct OpaqueOutput {
    // The linear colour of the image, then 1: an opaque pixel is drawn here.
    @location(0) albedo: vec4<f32>,
    // The normal, in the space of the camera, encoded as in a normal map, then 1.
    @location(1) normal: vec4<f32>,
    // The ambient occlusion, the roughness and the metallic, then 1.
    @location(2) orm: vec4<f32>,
    @builtin(frag_depth) depth: f32,
}

// What the transparency pass blends for each semi-transparent pixel.
struct TransparentOutput {
    // The light of the pixel, then its opacity.
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
}

// Half of a pixel: added before rounding down, to round to the nearest whole pixel, and the
// distance from the edge of a texel to its centre.
const HALF_PIXEL: f32 = 0.5;
// The clip space position of the top left corner of the target.
const CLIP_TOP_LEFT: vec2<f32> = vec2<f32>(-1.0, 1.0);
// Half of one step of an 8-bit alpha: the filtering of whole steps can round by less.
const HALF_ALPHA_STEP: f32 = 0.5 / 255.0;
// A pixel at least this opaque is opaque: drawn by the opaque pass, into the depth buffer.
const OPAQUE_ALPHA: f32 = 1.0 - HALF_ALPHA_STEP;
// A pixel less opaque than this one is fully transparent: neither pass draws it.
const VISIBLE_ALPHA: f32 = HALF_ALPHA_STEP;
// The sample of a depth map that adds nothing: `DEPTH_MAP_ZERO` in `depth_map.rs`.
const DEPTH_MAP_ZERO: f32 = 32768.0;
// How many samples of a depth map make one tile: `DEPTH_MAP_SAMPLES_PER_TILE` in `depth_map.rs`.
const DEPTH_MAP_SAMPLES_PER_TILE: f32 = 2048.0;

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<uniform> ambient: Ambient;
@group(1) @binding(0) var image: texture_2d<f32>;
@group(1) @binding(1) var image_sampler: sampler;
// The depth map of the sprite, of the size of its image, read texel by texel.
@group(2) @binding(0) var depth_map: texture_2d<u32>;
// The normal map of the sprite, of the size of its image, filtered as the image.
@group(3) @binding(0) var normal_map: texture_2d<f32>;
@group(3) @binding(1) var normal_sampler: sampler;
// The ORM map of the sprite, of the size of its image, filtered as the image.
@group(4) @binding(0) var orm_map: texture_2d<f32>;
@group(4) @binding(1) var orm_sampler: sampler;

@vertex
fn vertex(@builtin(vertex_index) index: u32, instance: Instance) -> VertexOutput {
    // The corners of the strip: (0, 0), (1, 0), (0, 1), (1, 1).
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    // The top left corner is rounded to a whole target pixel, so that a sprite at a scale of 1
    // covers whole pixels and is not blurred by the filtering.
    let exact_top_left = instance.origin * view.scale + view.origin_px;
    let top_left = floor(exact_top_left + HALF_PIXEL);
    let pixel = top_left + corner * instance.size * view.scale;
    // The depth is the one of the exact position of the sprite under the pixel, not of its
    // image moved by the rounding: the depths of two sprites rounded the other way stay
    // consistent, and the floor does not cut the row of the anchor of a character.
    let below_top = corner.y * instance.size.y + (top_left.y - exact_top_left.y) / view.scale;
    var out: VertexOutput;
    out.position = vec4<f32>(pixel * view.clip_per_px + CLIP_TOP_LEFT, 0.0, 1.0);
    out.uv = mix(instance.uv.xy, instance.uv.zw, corner);
    out.region = instance.uv;
    out.depth = instance.depth.x + instance.depth.y * below_top;
    return out;
}

// The texture coordinates of the pixel, kept half a texel inside the region: the filtering mixes
// a texel with its neighbours only up to the centre of the texels on the edge of the region, so
// it never reads a texel out of the region. For a whole image, the sampler clamps the same way.
fn texture_coordinates(in: VertexOutput) -> vec2<f32> {
    let half_texel = HALF_PIXEL / vec2<f32>(textureDimensions(image));
    return clamp(in.uv, in.region.xy + half_texel, in.region.zw - half_texel);
}

// The depth the depth map adds to the pixel, in tiles: the one of its texel under the pixel, kept
// inside the region. The depths are not filtered: mixing the depths of two texels across the
// edge of a shape would give a depth that neither has.
fn depth_map_tiles(in: VertexOutput) -> f32 {
    let size = vec2<i32>(textureDimensions(depth_map));
    let map_size = vec2<f32>(size);
    // The region is in whole texels: rounding removes the error of the texture coordinates.
    let first = vec2<i32>(round(in.region.xy * map_size));
    let last = vec2<i32>(round(in.region.zw * map_size)) - 1;
    // The second clamp keeps the single texel of the map of the sprites without a depth map.
    let texel = clamp(
        clamp(vec2<i32>(floor(in.uv * map_size)), first, last),
        vec2<i32>(0),
        size - 1,
    );
    let sample = f32(textureLoad(depth_map, texel, 0).r);
    return (sample - DEPTH_MAP_ZERO) / DEPTH_MAP_SAMPLES_PER_TILE;
}

// The depth of the pixel, in tiles from the depth of the camera.
fn pixel_depth_tiles(in: VertexOutput) -> f32 {
    return in.depth + depth_map_tiles(in);
}

// The depth of the pixel in the depth buffer.
fn pixel_depth(in: VertexOutput) -> f32 {
    return buffer_depth(pixel_depth_tiles(in));
}

// The normal of the pixel at the texture coordinates `uv`, in the space of the camera.
fn pixel_normal(uv: vec2<f32>) -> vec3<f32> {
    return decode_normal(textureSample(normal_map, normal_sampler, uv).rgb);
}

// The ambient occlusion, the roughness and the metallic of the pixel at the texture coordinates
// `uv`.
fn pixel_orm(uv: vec2<f32>) -> vec3<f32> {
    return textureSample(orm_map, orm_sampler, uv).rgb;
}

// The opaque pass: writes the opaque pixels only, into the buffers of the lighting.
@fragment
fn opaque(in: VertexOutput) -> OpaqueOutput {
    let uv = texture_coordinates(in);
    let color = textureSample(image, image_sampler, uv);
    // Sampled before the discard: the derivatives of the filtering need every pixel of a quad.
    let normal = pixel_normal(uv);
    let orm = pixel_orm(uv);
    if color.a < OPAQUE_ALPHA {
        discard;
    }
    return OpaqueOutput(
        vec4<f32>(color.rgb, 1.0),
        vec4<f32>(encode_normal(normal), 1.0),
        vec4<f32>(orm, 1.0),
        pixel_depth(in),
    );
}

// The transparency pass: draws the semi-transparent pixels only, the opaque ones being drawn
// already, lit as the lighting pass lights the opaque ones.
@fragment
fn transparent(in: VertexOutput) -> TransparentOutput {
    let uv = texture_coordinates(in);
    let color = textureSample(image, image_sampler, uv);
    let normal = pixel_normal(uv);
    let orm = pixel_orm(uv);
    if color.a >= OPAQUE_ALPHA || color.a < VISIBLE_ALPHA {
        discard;
    }
    let depth = pixel_depth_tiles(in);
    let light = ambient_light(ambient, color.rgb, normal, orm)
        + dynamic_light(in.position.xy, depth, color.rgb, normal, orm);
    return TransparentOutput(vec4<f32>(light, color.a), buffer_depth(depth));
}
