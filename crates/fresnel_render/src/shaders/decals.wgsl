// Decals (ADR 0081, `decal_pass.rs`): boxes changing the G-buffer after the sprites filled it. Follows `view.wgsl`,
// `octahedral.wgsl` and `screen_triangle.wgsl`.
//
// Each decal is a box drawn on the G-buffer's targets, where its front faces lie in front of the surface or on it,
// over the sprites taking decals (the stencil). Each pixel reads the depth there, finds the surface's point in the
// world and its place in the box, and leaves the pixel alone outside it. Inside, it lays the decal's image, projected
// along the box's aim, over the surface: its base color, ambient occlusion, roughness and metallic blended in by its
// coverage, its emission added, and, with relief (`fragment_relief`), its normals laid over the surface's. It never
// writes the depth, the thickness or the motion. Decals draw oldest first: the newest shows on top.
//
// The pixels refusing decals are tinted in the decals' debug view (`fragment_refusing`).

// The layers of the decal's page (`gpu_pages.rs`), as `sprites.wgsl` binds them; the depth layers are unused.
@group(1) @binding(0)
var albedo_texture: texture_2d<f32>;
@group(1) @binding(1)
var sprite_sampler: sampler;
@group(1) @binding(2)
var normal_texture: texture_2d<f32>;
@group(1) @binding(5)
var orm_texture: texture_2d<f32>;
@group(1) @binding(6)
var emission_texture: texture_2d<f32>;

// The surface the decals land on: the G-buffer's depth, and its normals before any decal (a copy, with relief).
@group(2) @binding(0)
var depth_target: texture_depth_2d;
@group(2) @binding(1)
var surface_normals: texture_2d<f32>;

// Vertices of a face of the box: two triangles.
const FACE_VERTICES: u32 = 6u;
// Each face's corners, across the face, its two triangles in turn.
const FACE_CORNERS: array<vec2<f32>, 6> = array<vec2<f32>, 6>(
    vec2<f32>(-1.0, -1.0),
    vec2<f32>(1.0, -1.0),
    vec2<f32>(-1.0, 1.0),
    vec2<f32>(-1.0, 1.0),
    vec2<f32>(1.0, -1.0),
    vec2<f32>(1.0, 1.0),
);
// The cosines of the angles between a surface's normal and the way back to the projector over which the decal fades
// out: whole up to 70°, gone from 85°, nothing on the surfaces turned away.
const FADE_START_COS: f32 = 0.342;
const FADE_END_COS: f32 = 0.087;
// Where the decal starts fading out towards the box's near and far faces, in fractions of the half depth: the box's
// ends cut no hard line across a surface.
const DEPTH_FADE_START: f32 = 0.8;
// The least size of a box's side on the screen and of a minification, against dividing by zero.
const LEAST: f32 = 1e-6;
// The tint of the pixels refusing decals in their debug view, and how much of it covers the base color.
const REFUSING_TINT: vec3<f32> = vec3<f32>(1.0, 0.0, 1.0);
const REFUSING_TINT_SHARE: f32 = 0.6;

// A decal (`DecalInstance` in `decal_list.rs`).
struct Instance {
    // The box's center in the world, meters.
    @location(0) center: vec3<f32>,
    // Half the box along the image's width, its height, and the aim.
    @location(1) half_width: vec3<f32>,
    @location(2) half_height: vec3<f32>,
    @location(3) half_depth: vec3<f32>,
    // Corners of the image's region of its page, fractions of the page from its top-left corner.
    @location(4) region_min: vec2<f32>,
    @location(5) region_max: vec2<f32>,
    // The weight of the base color, the relief and the ORM, then the emission's luminance, candelas per square meter,
    // each times the decal's opacity and fade.
    @location(6) weights: vec4<f32>,
    // 1 if the relief replaces the surface's, 0 if it is laid over it.
    @location(7) flatness: f32,
}

struct Fragment {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) @interpolate(flat) center: vec3<f32>,
    // The box's half sides, each divided by its squared length: a point's offset from the center, dotted with each,
    // gives its place across the box, from -1 to 1.
    @location(1) @interpolate(flat) across_width: vec3<f32>,
    @location(2) @interpolate(flat) across_height: vec3<f32>,
    @location(3) @interpolate(flat) across_depth: vec3<f32>,
    @location(4) @interpolate(flat) region_min: vec2<f32>,
    @location(5) @interpolate(flat) region_max: vec2<f32>,
    @location(6) @interpolate(flat) weights: vec4<f32>,
    // The box's half width and half height on the screen, in pixels: what the mipmap level the page is read at
    // follows.
    @location(7) @interpolate(flat) half_sides_px: vec2<f32>,
    @location(8) @interpolate(flat) flatness: f32,
}

// What a decal leaves of a pixel, before the targets blend it.
struct DecalPixel {
    albedo: vec3<f32>,
    orm: vec3<f32>,
    emission: vec3<f32>,
    // The world-space normal the relief gives the surface.
    normal: vec3<f32>,
    // How much of the surface the decal covers there: its image's coverage, faded by the angle and the depth.
    coverage: f32,
}

// With relief: every target of the G-buffer, the normal and motion's motion untouched (write mask).
struct ReliefColors {
    @location(0) albedo: vec4<f32>,
    @location(1) normal_motion: vec4<f32>,
    @location(2) orm: vec4<f32>,
    @location(3) emission: vec4<f32>,
}

// Without relief: the normals stay the surface's.
struct FlatColors {
    @location(0) albedo: vec4<f32>,
    @location(2) orm: vec4<f32>,
    @location(3) emission: vec4<f32>,
}

// `v` divided by its squared length.
fn across(v: vec3<f32>) -> vec3<f32> {
    return v / max(dot(v, v), LEAST);
}

// The length of `half_side`, a vector of the world, on the screen of `screen_size` pixels, in pixels.
fn on_screen_px(half_side: vec3<f32>, screen_size: vec2<f32>) -> f32 {
    return length((view.view_projection * vec4<f32>(half_side, 0.0)).xy * 0.5 * screen_size);
}

// The mipmap level `fragment`'s page is read at: the level showing as many of its texels per pixel as the box lays
// on the screen, along its most minified side, biased by `MipmapBias` as the sprites' pages are.
fn page_level(fragment: Fragment) -> f32 {
    let half_region = vec2<f32>(textureDimensions(albedo_texture)) * (fragment.region_max - fragment.region_min) * 0.5;
    let minification = half_region / max(fragment.half_sides_px, vec2<f32>(LEAST));
    return log2(max(max(minification.x, minification.y), LEAST)) + view.sprite_sampling.x;
}

// The corner `vertex_index` of the box of `decal`: 6 faces of 6 vertices. The faces turned away from the camera
// collapse to a point, so that each pixel runs once, whichever way the box's sides turn.
@vertex
fn vertex_box(@builtin(vertex_index) vertex_index: u32, decal: Instance) -> Fragment {
    let face = vertex_index / FACE_VERTICES;
    let axis = face / 2u;
    let side = select(-1.0, 1.0, (face & 1u) == 1u);
    let corner = FACE_CORNERS[vertex_index % FACE_VERTICES];
    // The face's side along its axis, its corner along the two others, in turn.
    let unrolled = vec3<f32>(side, corner);
    var local = unrolled.yzx;
    if axis == 0u {
        local = unrolled;
    } else if axis == 1u {
        local = unrolled.zxy;
    }
    let axes = mat3x3<f32>(decal.half_width, decal.half_height, decal.half_depth);
    let outward = axes * (vec3<f32>(vec3<u32>(0u, 1u, 2u) == vec3<u32>(axis)) * side);
    var fragment: Fragment;
    fragment.clip_position = view.view_projection * vec4<f32>(decal.center + axes * local, 1.0);
    if dot(outward, view.forward.xyz) > 0.0 {
        fragment.clip_position = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    fragment.center = decal.center;
    fragment.across_width = across(decal.half_width);
    fragment.across_height = across(decal.half_height);
    fragment.across_depth = across(decal.half_depth);
    fragment.region_min = decal.region_min;
    fragment.region_max = decal.region_max;
    fragment.weights = decal.weights;
    fragment.flatness = decal.flatness;
    let screen_size = vec2<f32>(textureDimensions(depth_target));
    fragment.half_sides_px = vec2<f32>(
        on_screen_px(decal.half_width, screen_size),
        on_screen_px(decal.half_height, screen_size),
    );
    return fragment;
}

// What `fragment`'s decal leaves of its pixel; discards the pixels outside the box, or which it does not cover.
fn decal_pixel(fragment: Fragment) -> DecalPixel {
    let pixel = vec2<i32>(fragment.clip_position.xy);
    let depth = textureLoad(depth_target, pixel, 0);
    let screen_size = vec2<f32>(textureDimensions(depth_target));
    let offset = world_position(fragment.clip_position.xy, screen_size, depth) - fragment.center;
    let local = vec3<f32>(
        dot(offset, fragment.across_width),
        dot(offset, fragment.across_height),
        dot(offset, fragment.across_depth),
    );
    if any(abs(local) > vec3<f32>(1.0)) {
        discard;
    }
    let surface = octahedral_decode(textureLoad(surface_normals, pixel, 0).rg);
    let to_projector = -normalize(fragment.across_depth);
    let angle_fade = smoothstep(FADE_END_COS, FADE_START_COS, dot(surface, to_projector));
    let depth_fade = 1.0 - smoothstep(DEPTH_FADE_START, 1.0, abs(local.z));
    // Texture rows go down from the top; the image's top is the box's +height.
    let uv = mix(fragment.region_min, fragment.region_max, vec2<f32>(local.x, -local.y) * 0.5 + 0.5);
    let level = page_level(fragment);
    let albedo = textureSampleLevel(albedo_texture, sprite_sampler, uv, level);
    let coverage = albedo.a * angle_fade * depth_fade;
    if coverage <= 0.0 {
        discard;
    }
    // The image's normals: X right, Y up the image, Z out of it towards the projector. On the surface: the box's
    // width laid on it, the surface's normal out of it. A decal flattening the surface (still water) stands on the
    // box's own axes instead, whatever the relief under it.
    let image_normal = octahedral_decode(textureSampleLevel(normal_texture, sprite_sampler, uv, level).rg);
    let width = normalize(fragment.across_width);
    let out = mix(surface, to_projector, fragment.flatness);
    let tangent = normalize(width - out * dot(out, width));
    let bitangent = cross(out, tangent);
    var pixel_out: DecalPixel;
    pixel_out.albedo = albedo.rgb;
    pixel_out.orm = textureSampleLevel(orm_texture, sprite_sampler, uv, level).rgb;
    pixel_out.emission = textureSampleLevel(emission_texture, sprite_sampler, uv, level).rgb;
    pixel_out.normal = tangent * image_normal.x + bitangent * image_normal.y + out * image_normal.z;
    pixel_out.coverage = coverage;
    return pixel_out;
}

// The colors both pipelines blend: the base color and the ORM over the surface's by their weighted coverage, the
// emission added.
fn flat_colors(fragment: Fragment, decal: DecalPixel) -> FlatColors {
    let shown = decal.coverage * fragment.weights;
    return FlatColors(
        vec4<f32>(decal.albedo, shown.x),
        vec4<f32>(decal.orm, shown.z),
        vec4<f32>(decal.emission * shown.w, 0.0),
    );
}

// A decal with relief: its normals laid over the surface's, which they replace by their weighted coverage.
@fragment
fn fragment_relief(fragment: Fragment) -> ReliefColors {
    let decal = decal_pixel(fragment);
    let colors = flat_colors(fragment, decal);
    let surface = octahedral_decode(textureLoad(surface_normals, vec2<i32>(fragment.clip_position.xy), 0).rg);
    let normal = normalize(mix(surface, decal.normal, decal.coverage * fragment.weights.y));
    return ReliefColors(colors.albedo, vec4<f32>(octahedral_encode(normal), 0.0, 0.0), colors.orm, colors.emission);
}

// A decal without relief: the surface keeps its normals.
@fragment
fn fragment_flat(fragment: Fragment) -> FlatColors {
    return flat_colors(fragment, decal_pixel(fragment));
}

// The decals' debug view: the pixels of the sprites refusing decals (the stencil), tinted.
@fragment
fn fragment_refusing() -> @location(0) vec4<f32> {
    return vec4<f32>(REFUSING_TINT, REFUSING_TINT_SHARE);
}
