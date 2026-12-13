// Sprites (docs/architecture/rendering.md): textured quads of the world, facing the camera. Follows `view.wgsl`,
// `octahedral.wgsl` and `thickness.wgsl`.
//
// The world's sprites fill the G-buffer (`gbuffer.rs`), opaque, their coverage tested against a half: plain
// sprites (`fragment_plain`) with the default material, packed sprites (`fragment_packed`) with every layer of
// their page, their depth and their thickness per pixel. The shadows draw them again, for what the screen hides
// (`shadow_hidden.wgsl`), and so do the picking (`picking_ids.wgsl`) and what shows through
// (`shows_through_mask.wgsl`). The profiling overlay blends its quads over the frame (`fragment_blended`).

// The batch's textures (`gpu_textures.rs`, `gpu_pages.rs`). Plain sprites and the overlay bind the first two;
// packed sprites bind them all, a layer of their page each.
@group(1) @binding(0)
var albedo_texture: texture_2d<f32>;
@group(1) @binding(1)
var sprite_sampler: sampler;
@group(1) @binding(2)
var normal_texture: texture_2d<f32>;
@group(1) @binding(3)
var depth_texture: texture_2d<f32>;
@group(1) @binding(4)
var back_depth_texture: texture_2d<f32>;
@group(1) @binding(5)
var orm_texture: texture_2d<f32>;
@group(1) @binding(6)
var emission_texture: texture_2d<f32>;

// Coverage below which a pixel shows nothing: albedo's alpha is 0 or 1, blended between pixels by sampling.
const COVERAGE_THRESHOLD: f32 = 0.5;
// The material of plain sprites: open to the sky (ambient occlusion 1), matte (roughness 1), not metallic.
const PLAIN_ORM: vec3<f32> = vec3<f32>(1.0, 1.0, 0.0);

// A sprite (`SpriteInstance` in `sprite_list.rs`).
struct Instance {
    // Where the anchor stands in the world, meters.
    @location(0) position: vec3<f32>,
    // Linear, from 0 to 1; alpha unused.
    @location(1) tint: vec4<f32>,
    // In the world, meters.
    @location(2) size: vec2<f32>,
    // Fractions of the size, from the bottom-left corner.
    @location(3) anchor: vec2<f32>,
    // Corners of the texture's region, fractions of the texture from its top-left corner.
    @location(4) region_min: vec2<f32>,
    @location(5) region_max: vec2<f32>,
    // Meters along the view from the anchor's depth that the depth layer's 0 and 1 stand for.
    @location(6) depth_range: vec2<f32>,
    // Luminance of the emission layer's white, candelas per square meter.
    @location(7) emission_nits: f32,
    // How far the anchor moved since the previous frame, meters.
    @location(8) motion: vec3<f32>,
}

struct Fragment {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec3<f32>,
    @location(2) @interpolate(flat) depth_range: vec2<f32>,
    @location(3) @interpolate(flat) emission_nits: f32,
    // Where the point shows on the screen, in clip space without the jitter (the view is orthographic: `w` is 1),
    // this frame and the previous one.
    @location(4) steady_position: vec2<f32>,
    @location(5) previous_position: vec2<f32>,
}

// What a sprite writes to the G-buffer's color targets, in the order of `GBuffer::color_targets`.
struct GBufferColors {
    // Linear base color; alpha unused.
    @location(0) albedo: vec4<f32>,
    // The world-space normal in the octahedral mapping; then how far the point moved on the screen since the
    // previous frame, in fractions of the screen, y going down.
    @location(1) normal_motion: vec4<f32>,
    // Ambient occlusion, roughness, metallic; the thickness in alpha (`thickness.wgsl`).
    @location(2) orm: vec4<f32>,
    // Emitted light, linear, candelas per square meter; alpha unused.
    @location(3) emission: vec4<f32>,
}

// The G-buffer's colors, as `GBufferColors`, and a depth of its own for each pixel.
struct GBufferPixel {
    @location(0) albedo: vec4<f32>,
    @location(1) normal_motion: vec4<f32>,
    @location(2) orm: vec4<f32>,
    @location(3) emission: vec4<f32>,
    @builtin(frag_depth) depth: f32,
}

@vertex
fn vertex_main(@builtin(vertex_index) corner_index: u32, sprite: Instance) -> Fragment {
    return sprite_vertex(corner_index, sprite);
}

// The corner `corner_index` of the quad of `sprite`: what `vertex_main` gives, and what other vertex shaders start from.
fn sprite_vertex(corner_index: u32, sprite: Instance) -> Fragment {
    // The quad is a strip of four corners: bottom-left, bottom-right, top-left, top-right.
    let corner = vec2<f32>(f32(corner_index & 1u), f32(corner_index >> 1u));
    let offset = (corner - sprite.anchor) * sprite.size;
    let world = sprite.position + view.right.xyz * offset.x + view.up.xyz * offset.y;
    var fragment: Fragment;
    fragment.clip_position = view.view_projection * vec4<f32>(world, 1.0);
    // Texture rows go down from the top.
    fragment.uv = mix(sprite.region_min, sprite.region_max, vec2<f32>(corner.x, 1.0 - corner.y));
    fragment.tint = sprite.tint.rgb;
    fragment.depth_range = sprite.depth_range;
    fragment.emission_nits = sprite.emission_nits;
    // A depth offset along the view does not move a point on the screen of an orthographic camera: the quad's
    // motion is every pixel's.
    fragment.steady_position = steady_clip_position(world).xy;
    fragment.previous_position = (view.previous_view_projection * vec4<f32>(world - sprite.motion, 1.0)).xy;
    return fragment;
}

// Where `fragment` shows in clip space without the jitter: what layers that must stay still from frame to frame
// where the picture settles draw at (`picking_ids.wgsl`, `shows_through_mask.wgsl`).
fn steady_clip(fragment: Fragment) -> vec4<f32> {
    // The view is orthographic: `w` is 1, and the steady position is the clip position without the jitter.
    return vec4<f32>(fragment.steady_position, fragment.clip_position.zw);
}

// The G-buffer's colors of a pixel of `fragment`, of base color `albedo`, facing `normal`, of material `orm`,
// glowing `emission`, of the stored `thickness` (`thickness.wgsl`).
fn gbuffer_colors(
    fragment: Fragment,
    albedo: vec3<f32>,
    normal: vec3<f32>,
    orm: vec3<f32>,
    emission: vec3<f32>,
    thickness: f32,
) -> GBufferColors {
    var colors: GBufferColors;
    colors.albedo = vec4<f32>(albedo, 1.0);
    // Clip space spans 2 across the screen, y going up.
    let motion = (fragment.steady_position - fragment.previous_position) * vec2<f32>(0.5, -0.5);
    colors.normal_motion = vec4<f32>(octahedral_encode(normal), motion);
    colors.orm = vec4<f32>(orm, thickness);
    colors.emission = vec4<f32>(emission, 0.0);
    return colors;
}

// A plain sprite: its image as the base color, the default material, facing the camera, flat at its anchor's depth,
// of an unknown thickness.
@fragment
fn fragment_plain(fragment: Fragment) -> GBufferColors {
    let albedo = textureSample(albedo_texture, sprite_sampler, fragment.uv);
    if albedo.a < COVERAGE_THRESHOLD {
        discard;
    }
    let color = albedo.rgb * fragment.tint;
    return gbuffer_colors(
        fragment,
        color,
        -view.forward.xyz,
        PLAIN_ORM,
        color * fragment.emission_nits,
        UNKNOWN_THICKNESS,
    );
}

// Where a pixel of a packed sprite lies along the view, from its depth layers.
struct PackedDepth {
    // The depth buffer's value.
    depth: f32,
    // Meters its model reaches behind it, at most `MAX_THICKNESS_M`.
    thickness_m: f32,
}

// A layer of the page of a packed sprite at `fragment`'s point. The pages' mipmaps are read at the level the sprite's
// size on screen asks for, biased by `MipmapBias`.
fn sample_page(page_layer: texture_2d<f32>, fragment: Fragment) -> vec4<f32> {
    return textureSampleBias(page_layer, sprite_sampler, fragment.uv, view.sprite_sampling.x);
}

// Where the pixel of a packed sprite at `fragment` lies along the view, from its depth layers.
fn packed_depth(fragment: Fragment) -> PackedDepth {
    let depth = sample_page(depth_texture, fragment).r;
    let back_depth = sample_page(back_depth_texture, fragment).r;
    let range_m = fragment.depth_range.y - fragment.depth_range.x;
    // The quad stands at its anchor's depth; the depth layer tells how far behind or before it each pixel lies.
    let offset_m = mix(fragment.depth_range.x, fragment.depth_range.y, depth);
    return PackedDepth(
        fragment.clip_position.z + offset_m * view.forward.w,
        clamp((back_depth - depth) * range_m, 0.0, MAX_THICKNESS_M),
    );
}

// A packed sprite: every layer of its page, each pixel at the depth its depth layer gives, as thick as its back
// depth layer gives.
@fragment
fn fragment_packed(fragment: Fragment) -> GBufferPixel {
    let albedo = sample_page(albedo_texture, fragment);
    let normal = sample_page(normal_texture, fragment).rg;
    let place = packed_depth(fragment);
    let orm = sample_page(orm_texture, fragment).rgb;
    let emission = sample_page(emission_texture, fragment).rgb;
    if albedo.a < COVERAGE_THRESHOLD {
        discard;
    }
    let colors = gbuffer_colors(
        fragment,
        albedo.rgb * fragment.tint,
        octahedral_decode(normal),
        orm,
        emission * fragment.emission_nits,
        encode_thickness(place.thickness_m),
    );
    return GBufferPixel(colors.albedo, colors.normal_motion, colors.orm, colors.emission, place.depth);
}

// The profiling overlay: its quads blended over the frame, alpha not premultiplied.
@fragment
fn fragment_blended(fragment: Fragment) -> @location(0) vec4<f32> {
    let texel = textureSample(albedo_texture, sprite_sampler, fragment.uv);
    return vec4<f32>(texel.rgb * fragment.tint, texel.a);
}
