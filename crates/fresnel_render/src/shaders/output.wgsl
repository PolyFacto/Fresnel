// The frame's image, made from the G-buffer (`output_pass.rs`): its base color, unlit until lighting comes, or
// one of its layers for the debug view. Follows `octahedral.wgsl`.

// The G-buffer (`gbuffer.rs`).
@group(0) @binding(0)
var albedo_target: texture_2d<f32>;
@group(0) @binding(1)
var normal_target: texture_2d<f32>;
@group(0) @binding(2)
var orm_target: texture_2d<f32>;
@group(0) @binding(3)
var emission_target: texture_2d<f32>;
@group(0) @binding(4)
var depth_target: texture_depth_2d;

// `OutputSettings` in `output_pass.rs`.
struct Settings {
    // Linear, where nothing was drawn; alpha unused.
    clear_color: vec4<f32>,
    // The depth buffer's value at the camera's target.
    target_depth: f32,
    // How much the depth buffer's value grows per meter along the view.
    depth_per_meter: f32,
    // What the image shows: an `OutputView`.
    shown: u32,
}

@group(0) @binding(5)
var<uniform> settings: Settings;

// `OutputView` in `output_pass.rs`.
const SHOW_ALBEDO: u32 = 0u;
const SHOW_NORMAL: u32 = 1u;
const SHOW_DEPTH: u32 = 2u;
const SHOW_ROUGHNESS: u32 = 3u;
const SHOW_METALLIC: u32 = 4u;
const SHOW_AMBIENT_OCCLUSION: u32 = 5u;

// The depth buffer's value where nothing was drawn (`FAR_DEPTH`).
const FAR_DEPTH: f32 = 1.0;
// Meters before and behind the camera's target the depth view shades, from white to black.
const DEPTH_VIEW_HALF_RANGE_M: f32 = 10.0;
// Meters between two of the depth view's contour lines, and their thickness, a fraction of that.
const DEPTH_CONTOUR_M: f32 = 1.0;
const DEPTH_CONTOUR_WIDTH: f32 = 0.06;
// How dark the contour lines are, a fraction of the shade they cross.
const DEPTH_CONTOUR_SHADE: f32 = 0.6;

@vertex
fn vertex_main(@builtin(vertex_index) corner: u32) -> @builtin(position) vec4<f32> {
    // One triangle covering the screen: (-1, -1), (3, -1), (-1, 3).
    let uv = vec2<f32>(f32((corner << 1u) & 2u), f32(corner & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

// The depth view: nearer is lighter, with a contour line every meter.
fn depth_shade(depth: f32) -> vec3<f32> {
    let behind_m = (depth - settings.target_depth) / settings.depth_per_meter;
    let shade = clamp(0.5 - 0.5 * behind_m / DEPTH_VIEW_HALF_RANGE_M, 0.0, 1.0);
    let is_contour = fract(behind_m / DEPTH_CONTOUR_M) < DEPTH_CONTOUR_WIDTH;
    return vec3<f32>(select(shade, shade * DEPTH_CONTOUR_SHADE, is_contour));
}

@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(position.xy);
    let depth = textureLoad(depth_target, pixel, 0);
    if depth >= FAR_DEPTH {
        let background = select(vec3<f32>(0.0), settings.clear_color.rgb, settings.shown == SHOW_ALBEDO);
        return vec4<f32>(background, 1.0);
    }
    let orm = textureLoad(orm_target, pixel, 0).rgb;
    var color: vec3<f32>;
    switch settings.shown {
        case SHOW_ALBEDO: {
            color = textureLoad(albedo_target, pixel, 0).rgb;
        }
        case SHOW_NORMAL: {
            color = octahedral_decode(textureLoad(normal_target, pixel, 0).rg) * 0.5 + 0.5;
        }
        case SHOW_DEPTH: {
            color = depth_shade(depth);
        }
        case SHOW_ROUGHNESS: {
            color = vec3<f32>(orm.g);
        }
        case SHOW_METALLIC: {
            color = vec3<f32>(orm.b);
        }
        case SHOW_AMBIENT_OCCLUSION: {
            color = vec3<f32>(orm.r);
        }
        default: {
            color = textureLoad(emission_target, pixel, 0).rgb;
        }
    }
    return vec4<f32>(color, 1.0);
}
