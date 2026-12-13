// The mask of what shows through what hides it (`shows_through_pass.rs`, ADR 0076): the sprites of the entities
// showing through drawn again, each pixel they cover marked with their color, as hidden where it lies behind what the
// G-buffer shows there, as shown elsewhere; `shows_through.wgsl` draws their silhouettes from it. Drawn without the
// temporal anti-aliasing's jitter, so that silhouettes stay still where the picture settles. Every other sprite's quad
// collapses to a point and draws nothing. Follows `view.wgsl`, `octahedral.wgsl`, `thickness.wgsl` and `sprites.wgsl`.

// The color each sprite of the frame's list shows through in, in its order (`ShowsThrough::gpu_color`): red, green,
// blue and alpha in 8 bits each, red the lowest; alpha 0 for a sprite that does not show through.
@group(2) @binding(0)
var<storage, read> colors: array<u32>;
// The G-buffer's depth: what the frame shows at each pixel.
@group(2) @binding(1)
var shown_depth: texture_depth_2d;

// The mask's alpha where a sprite showing through is hidden, and where it shows (`shows_through.wgsl`); 0 where none
// is drawn.
const HIDDEN: f32 = 1.0;
const SHOWN: f32 = 0.5;
// How far behind what the frame shows a sprite's pixel must lie to count as hidden, in meters: more than the depth
// the G-buffer holds of the sprite itself differs by from what the mask computes (filtering, rounding), so that a
// sprite is never hidden by itself; far less than a golf ball's radius (21 mm), so that a rail in front of a ball
// hides it.
const HIDDEN_MARGIN_M: f32 = 0.005;
// Where a sprite that does not show through puts its corners: all at one point, out of the clip space's depth, which
// draws nothing.
const COLLAPSED: vec4<f32> = vec4<f32>(0.0, 0.0, -1.0, 1.0);

// The corner of a sprite's quad as the mask draws it: the sprite's `Fragment` (`sprites.wgsl`), without the jitter,
// and the color it shows through in.
struct MaskVertex {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec3<f32>,
    @location(2) @interpolate(flat) depth_range: vec2<f32>,
    @location(3) @interpolate(flat) emission_nits: f32,
    @location(4) steady_position: vec2<f32>,
    @location(5) previous_position: vec2<f32>,
    @location(6) @interpolate(flat) color: vec4<f32>,
}

@vertex
fn vertex_mask(
    @builtin(vertex_index) corner_index: u32,
    @builtin(instance_index) instance_index: u32,
    sprite: Instance,
) -> MaskVertex {
    let color = unpack4x8unorm(colors[instance_index]);
    let fragment = sprite_vertex(corner_index, sprite);
    var corner = MaskVertex(
        steady_clip(fragment),
        fragment.uv,
        fragment.tint,
        fragment.depth_range,
        fragment.emission_nits,
        fragment.steady_position,
        fragment.previous_position,
        color,
    );
    if color.a == 0.0 {
        corner.clip_position = COLLAPSED;
    }
    return corner;
}

// The mask's value at `position` for a pixel of a sprite showing through in `color`, at `depth` in the depth buffer.
fn mask_pixel(position: vec2<f32>, depth: f32, color: vec4<f32>) -> vec4<f32> {
    let shown = textureLoad(shown_depth, vec2<i32>(position), 0);
    let is_hidden = depth > shown + HIDDEN_MARGIN_M * view.forward.w;
    return vec4<f32>(color.rgb, select(SHOWN, HIDDEN, is_hidden));
}

// A plain sprite, flat at its anchor's depth.
@fragment
fn fragment_mask_plain(fragment: Fragment, @location(6) @interpolate(flat) color: vec4<f32>) -> @location(0) vec4<f32> {
    let albedo = textureSample(albedo_texture, sprite_sampler, fragment.uv);
    if albedo.a < COVERAGE_THRESHOLD {
        discard;
    }
    return mask_pixel(fragment.clip_position.xy, fragment.clip_position.z, color);
}

// `fragment` moved to the point of its sprite the G-buffer holds at its pixel: the jitter moved the G-buffer's view
// by a fraction of a pixel, the mask's not. Compared at that point, the depth the G-buffer holds of the sprite
// itself is the one the mask computes, wherever it varies within a pixel (the edge of a ball).
fn jittered(fragment: Fragment) -> Fragment {
    let size = vec2<f32>(textureDimensions(shown_depth));
    // The jitter in pixels, back: clip space spans 2 across the screen, y going up, pixels going down.
    let offset_px = vec2<f32>(-view.jitter.x, view.jitter.y) * size * 0.5;
    var moved = fragment;
    moved.uv = fragment.uv + dpdx(fragment.uv) * offset_px.x + dpdy(fragment.uv) * offset_px.y;
    return moved;
}

// A packed sprite, each pixel at the depth its depth layers give.
@fragment
fn fragment_mask_packed(fragment: Fragment, @location(6) @interpolate(flat) color: vec4<f32>) -> @location(0) vec4<f32> {
    let albedo = sample_page(albedo_texture, fragment);
    let place = packed_depth(jittered(fragment));
    if albedo.a < COVERAGE_THRESHOLD {
        discard;
    }
    return mask_pixel(fragment.clip_position.xy, place.depth, color);
}
