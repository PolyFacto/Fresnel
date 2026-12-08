// Sprites (docs/architecture/rendering.md): textured quads of the world, facing the camera, drawn from the
// farthest to the nearest and blended over what is behind them. Follows `view.wgsl`.

// The texture of the batch (`gpu_textures.rs`).
@group(1) @binding(0)
var sprite_texture: texture_2d<f32>;
@group(1) @binding(1)
var sprite_sampler: sampler;

// A sprite (`SpriteInstance` in `sprite_list.rs`).
struct Instance {
    // Where the anchor stands in the world, meters.
    @location(0) position: vec3<f32>,
    // Linear.
    @location(1) tint: vec3<f32>,
    // In the world, meters.
    @location(2) size: vec2<f32>,
    // Fractions of the size, from the bottom-left corner.
    @location(3) anchor: vec2<f32>,
    // Corners of the texture's region, fractions of the texture from its top-left corner.
    @location(4) region_min: vec2<f32>,
    @location(5) region_max: vec2<f32>,
}

struct Fragment {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec3<f32>,
}

@vertex
fn vertex_main(@builtin(vertex_index) corner_index: u32, sprite: Instance) -> Fragment {
    // The quad is a strip of four corners: bottom-left, bottom-right, top-left, top-right.
    let corner = vec2<f32>(f32(corner_index & 1u), f32(corner_index >> 1u));
    let offset = (corner - sprite.anchor) * sprite.size;
    let world = sprite.position + view.right.xyz * offset.x + view.up.xyz * offset.y;
    var fragment: Fragment;
    fragment.clip_position = view.view_projection * vec4<f32>(world, 1.0);
    // Texture rows go down from the top.
    fragment.uv = mix(sprite.region_min, sprite.region_max, vec2<f32>(corner.x, 1.0 - corner.y));
    fragment.tint = sprite.tint;
    return fragment;
}

@fragment
fn fragment_main(fragment: Fragment) -> @location(0) vec4<f32> {
    let texel = textureSample(sprite_texture, sprite_sampler, fragment.uv);
    return vec4<f32>(texel.rgb * fragment.tint, texel.a);
}
