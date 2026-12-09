// The frame's image (`output_pass.rs`): the light buffer, clipped to what the screen shows until tonemapping
// ([issue #79](https://github.com/PolyFacto/Fresnel/issues/79)), or a layer of the G-buffer for the debug view.
// Follows `octahedral.wgsl`, `screen_triangle.wgsl` and `gbuffer.wgsl`.

// The lit image, multiplied by the exposure (`lighting_pass.rs`).
@group(0) @binding(0)
var light_buffer: texture_2d<f32>;

// `OutputSettings` in `output_pass.rs`.
struct Settings {
    // The depth buffer's value at the camera's target.
    target_depth: f32,
    // How much the depth buffer's value grows per meter along the view.
    depth_per_meter: f32,
    // What the image shows: an `OutputView`.
    shown: u32,
    // Multiplies luminance into the value shown (`Exposure::scale`).
    exposure: f32,
}

@group(0) @binding(1)
var<uniform> settings: Settings;

// `OutputView` in `output_pass.rs`: the picture and the light alone come from the light buffer.
const SHOW_PICTURE: u32 = 0u;
const SHOW_LIGHT_ALONE: u32 = 1u;
const SHOW_ALBEDO: u32 = 2u;
const SHOW_NORMAL: u32 = 3u;
const SHOW_DEPTH: u32 = 4u;
const SHOW_ROUGHNESS: u32 = 5u;
const SHOW_METALLIC: u32 = 6u;
const SHOW_AMBIENT_OCCLUSION: u32 = 7u;

// Meters before and behind the camera's target the depth view shades, from white to black.
const DEPTH_VIEW_HALF_RANGE_M: f32 = 10.0;
// Meters between two of the depth view's contour lines, and their thickness, a fraction of that.
const DEPTH_CONTOUR_M: f32 = 1.0;
const DEPTH_CONTOUR_WIDTH: f32 = 0.06;
// How dark the contour lines are, a fraction of the shade they cross.
const DEPTH_CONTOUR_SHADE: f32 = 0.6;

// The depth view: nearer is lighter, with a contour line every meter.
fn depth_shade(depth: f32) -> vec3<f32> {
    let behind_m = (depth - settings.target_depth) / settings.depth_per_meter;
    let shade = clamp(0.5 - 0.5 * behind_m / DEPTH_VIEW_HALF_RANGE_M, 0.0, 1.0);
    let is_contour = fract(behind_m / DEPTH_CONTOUR_M) < DEPTH_CONTOUR_WIDTH;
    return vec3<f32>(select(shade, shade * DEPTH_CONTOUR_SHADE, is_contour));
}

// The layer of the G-buffer the debug view shows at `pixel`: black where nothing was drawn.
fn layer(pixel: vec2<i32>) -> vec3<f32> {
    let depth = load_depth(pixel);
    if depth >= FAR_DEPTH {
        return vec3<f32>(0.0);
    }
    let surface = load_surface(pixel);
    switch settings.shown {
        case SHOW_ALBEDO: {
            return surface.albedo;
        }
        case SHOW_NORMAL: {
            return surface.normal * 0.5 + 0.5;
        }
        case SHOW_DEPTH: {
            return depth_shade(depth);
        }
        case SHOW_ROUGHNESS: {
            return vec3<f32>(surface.roughness);
        }
        case SHOW_METALLIC: {
            return vec3<f32>(surface.metallic);
        }
        case SHOW_AMBIENT_OCCLUSION: {
            return vec3<f32>(surface.ambient_occlusion);
        }
        default: {
            return surface.emission * settings.exposure;
        }
    }
}

@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(position.xy);
    var color: vec3<f32>;
    if settings.shown == SHOW_PICTURE || settings.shown == SHOW_LIGHT_ALONE {
        color = textureLoad(light_buffer, pixel, 0).rgb;
    } else {
        color = layer(pixel);
    }
    // What lies above white is clipped, until tonemapping rolls it off.
    return vec4<f32>(min(color, vec3<f32>(1.0)), 1.0);
}
