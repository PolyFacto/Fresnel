// Sprites (docs/architecture/rendering.md): textured quads of the world, facing the camera. Follows `view.wgsl`
// and `octahedral.wgsl`.
//
// The world's sprites fill the G-buffer (`gbuffer.rs`), opaque, their coverage tested against a half: plain
// sprites (`fragment_plain`) with the default material, packed sprites (`fragment_packed`) with every layer of
// their page and their depth per pixel. The profiling overlay blends its quads over the frame
// (`fragment_blended`).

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
var orm_texture: texture_2d<f32>;
@group(1) @binding(5)
var emission_texture: texture_2d<f32>;

// Coverage below which a pixel shows nothing: albedo's alpha is 0 or 1, blended between pixels by sampling.
const COVERAGE_THRESHOLD: f32 = 0.5;
// The material of plain sprites: open to the sky (ambient occlusion 1), matte (roughness 1), not metallic.
const PLAIN_ORM: vec3<f32> = vec3<f32>(1.0, 1.0, 0.0);
// Samples of the sprite's coverage per pixel searching for its edge (`edge_offset_toward`).
const EDGE_SEARCH_STEPS: u32 = 4u;
// What `edge_offset_toward` gives when it finds no edge: farther than any it finds.
const UNFOUND_EDGE_PX: f32 = 2.0 * EDGE_REACH_PX;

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
}

struct Fragment {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec3<f32>,
    @location(2) @interpolate(flat) depth_range: vec2<f32>,
    @location(3) @interpolate(flat) emission_nits: f32,
}

// What a sprite writes to the G-buffer's color targets, in the order of `GBuffer::color_targets`.
struct GBufferColors {
    // Linear base color; alpha: where the sprite's edge passes across the screen (`edge_offsets`).
    @location(0) albedo: vec4<f32>,
    // The world-space normal in the octahedral mapping; blue and alpha unused.
    @location(1) normal: vec4<f32>,
    // Ambient occlusion, roughness, metallic; alpha: where the sprite's edge passes down the screen.
    @location(2) orm: vec4<f32>,
    // Emitted light, linear, candelas per square meter; alpha unused.
    @location(3) emission: vec4<f32>,
}

// The G-buffer's colors, as `GBufferColors`, and a depth of its own for each pixel.
struct GBufferPixel {
    @location(0) albedo: vec4<f32>,
    @location(1) normal: vec4<f32>,
    @location(2) orm: vec4<f32>,
    @location(3) emission: vec4<f32>,
    @builtin(frag_depth) depth: f32,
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
    fragment.tint = sprite.tint.rgb;
    fragment.depth_range = sprite.depth_range;
    fragment.emission_nits = sprite.emission_nits;
    return fragment;
}

// The sprite's coverage at `uv`: its image's alpha, 0 or 1, blended between texels by sampling.
fn coverage_at(uv: vec2<f32>) -> f32 {
    return textureSampleLevel(albedo_texture, sprite_sampler, uv, 0.0).a;
}

// The offset from the pixel at `uv`, of coverage `coverage`, to where coverage first falls below the threshold
// toward `side` (1 or -1) along `pixel_step`, a pixel in texture coordinates; `UNFOUND_EDGE_PX` if it stays
// above for `EDGE_REACH_PX`. Signed: toward `side`.
fn edge_offset_toward(uv: vec2<f32>, pixel_step: vec2<f32>, coverage: f32, side: f32) -> f32 {
    let reach_step = side * EDGE_REACH_PX * pixel_step;
    if coverage_at(uv + reach_step) >= COVERAGE_THRESHOLD {
        return UNFOUND_EDGE_PX;
    }
    var previous = coverage;
    for (var index = 1u; index <= EDGE_SEARCH_STEPS; index++) {
        let share = f32(index) / f32(EDGE_SEARCH_STEPS);
        let current = coverage_at(uv + share * reach_step);
        if current < COVERAGE_THRESHOLD {
            let crossing = (previous - COVERAGE_THRESHOLD) / (previous - current);
            let steps = f32(index - 1u) + crossing;
            return side * EDGE_REACH_PX * steps / f32(EDGE_SEARCH_STEPS);
        }
        previous = current;
    }
    return UNFOUND_EDGE_PX;
}

// Where the sprite's edge passes near the pixel at `uv`, of coverage `coverage`, as the G-buffer records it
// (`edge_offsets.wgsl`): searched across and down the screen toward where coverage falls, the nearer kept, the
// other axis left without edge. Reads the neighbors' texture coordinates: called by every pixel of the quad.
fn edge_offsets(uv: vec2<f32>, coverage: f32) -> vec2<f32> {
    let across = dpdx(uv);
    let down = dpdy(uv);
    let side = select(
        vec2<f32>(1.0),
        vec2<f32>(-1.0),
        vec2<bool>(
            coverage_at(uv - across) < coverage_at(uv + across),
            coverage_at(uv - down) < coverage_at(uv + down),
        ),
    );
    let found = vec2<f32>(
        edge_offset_toward(uv, across, coverage, side.x),
        edge_offset_toward(uv, down, coverage, side.y),
    );
    let is_across_nearer = abs(found.x) <= abs(found.y);
    let nearest = select(found.y, found.x, is_across_nearer);
    let offset = select(nearest, NO_EDGE_OFFSET_PX, abs(nearest) > EDGE_REACH_PX);
    let offsets = select(
        vec2<f32>(NO_EDGE_OFFSET_PX, offset),
        vec2<f32>(offset, NO_EDGE_OFFSET_PX),
        is_across_nearer,
    );
    return vec2<f32>(encode_edge_offset(offsets.x), encode_edge_offset(offsets.y));
}

// The G-buffer's colors of a pixel of base color `albedo`, facing `normal`, of material `orm`, glowing `emission`,
// near the sprite's edge as `edges` (`edge_offsets`) says.
fn gbuffer_colors(
    albedo: vec3<f32>,
    normal: vec3<f32>,
    orm: vec3<f32>,
    emission: vec3<f32>,
    edges: vec2<f32>,
) -> GBufferColors {
    var colors: GBufferColors;
    colors.albedo = vec4<f32>(albedo, edges.x);
    colors.normal = vec4<f32>(octahedral_encode(normal), 0.0, 0.0);
    colors.orm = vec4<f32>(orm, edges.y);
    colors.emission = vec4<f32>(emission, 0.0);
    return colors;
}

// A plain sprite: its image as the base color, the default material, facing the camera, flat at its anchor's depth.
@fragment
fn fragment_plain(fragment: Fragment) -> GBufferColors {
    let albedo = textureSample(albedo_texture, sprite_sampler, fragment.uv);
    // Before the coverage test: derivatives need every pixel of the quad.
    let edges = edge_offsets(fragment.uv, albedo.a);
    if albedo.a < COVERAGE_THRESHOLD {
        discard;
    }
    return gbuffer_colors(albedo.rgb * fragment.tint, -view.forward.xyz, PLAIN_ORM, vec3<f32>(0.0), edges);
}

// A packed sprite: every layer of its page, each pixel at the depth its depth layer gives.
@fragment
fn fragment_packed(fragment: Fragment) -> GBufferPixel {
    let albedo = textureSample(albedo_texture, sprite_sampler, fragment.uv);
    let normal = textureSample(normal_texture, sprite_sampler, fragment.uv).rg;
    let depth = textureSample(depth_texture, sprite_sampler, fragment.uv).r;
    let orm = textureSample(orm_texture, sprite_sampler, fragment.uv).rgb;
    let emission = textureSample(emission_texture, sprite_sampler, fragment.uv).rgb;
    // Before the coverage test: derivatives need every pixel of the quad.
    let edges = edge_offsets(fragment.uv, albedo.a);
    if albedo.a < COVERAGE_THRESHOLD {
        discard;
    }
    let colors = gbuffer_colors(
        albedo.rgb * fragment.tint,
        octahedral_decode(normal),
        orm,
        emission * fragment.emission_nits,
        edges,
    );
    // The quad stands at its anchor's depth; the depth layer tells how far behind or before it each pixel lies.
    let offset_m = mix(fragment.depth_range.x, fragment.depth_range.y, depth);
    return GBufferPixel(
        colors.albedo,
        colors.normal,
        colors.orm,
        colors.emission,
        fragment.clip_position.z + offset_m * view.forward.w,
    );
}

// The profiling overlay: its quads blended over the frame, alpha not premultiplied.
@fragment
fn fragment_blended(fragment: Fragment) -> @location(0) vec4<f32> {
    let texel = textureSample(albedo_texture, sprite_sampler, fragment.uv);
    return vec4<f32>(texel.rgb * fragment.tint, texel.a);
}
