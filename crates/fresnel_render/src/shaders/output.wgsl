// The frame's image (`output_pass.rs`): the light buffer, clipped to what the screen shows until tonemapping
// ([issue #79](https://github.com/PolyFacto/Fresnel/issues/79)), or for the debug view, the lights per tile or a
// layer of the G-buffer. Follows `octahedral.wgsl`, `screen_triangle.wgsl`, `gbuffer.wgsl` and `light_tiles.wgsl`.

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
// The frame's lighting and the lights each tile lists (`gpu_lights.rs`), for the heat map; the point lights,
// binding 3, are not read.
@group(0) @binding(2)
var<uniform> lighting: Lighting;
@group(0) @binding(4)
var<storage, read> tile_lights: array<u32>;

// `OutputView` in `output_pass.rs`: the picture, the light alone and the lights per tile come from the light
// buffer.
const SHOW_PICTURE: u32 = 0u;
const SHOW_LIGHT_ALONE: u32 = 1u;
const SHOW_LIGHTS_PER_TILE: u32 = 2u;
const SHOW_ALBEDO: u32 = 3u;
const SHOW_NORMAL: u32 = 4u;
const SHOW_DEPTH: u32 = 5u;
const SHOW_ROUGHNESS: u32 = 6u;
const SHOW_METALLIC: u32 = 7u;
const SHOW_AMBIENT_OCCLUSION: u32 = 8u;

// The heat map's colors, from a tile listing one light to one listing the most a tile takes, on a logarithmic
// scale: blue, green, yellow, red.
const HEAT_COLORS: array<vec3<f32>, 4> = array<vec3<f32>, 4>(
    vec3<f32>(0.0, 0.2, 1.0),
    vec3<f32>(0.0, 0.9, 0.2),
    vec3<f32>(1.0, 0.9, 0.0),
    vec3<f32>(1.0, 0.0, 0.0),
);
// Steps between the heat map's colors.
const HEAT_STEPS: u32 = 3u;
// A tile touched by more lights than it lists: magenta.
const OVERFLOW_COLOR: vec3<f32> = vec3<f32>(1.0, 0.0, 1.0);
// How much the heat map's color covers the picture, in grey beneath it.
const HEAT_OPACITY: f32 = 0.6;
// How dark the edges of the tiles are drawn, a fraction of what they cross.
const TILE_EDGE_SHADE: f32 = 0.5;
// Weights of red, green and blue in the brightness of a linear color (Rec. 709).
const LUMINANCE_WEIGHTS: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);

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

// The heat map's color for a tile touched by `count` lights.
fn heat(count: u32) -> vec3<f32> {
    if count > lighting.max_lights_per_tile {
        return OVERFLOW_COLOR;
    }
    // At least 2, whose logarithm is not 0.
    let most = max(lighting.max_lights_per_tile, 2u);
    let position = saturate(log2(f32(count)) / log2(f32(most))) * f32(HEAT_STEPS);
    let step = min(u32(position), HEAT_STEPS - 1u);
    return mix(HEAT_COLORS[step], HEAT_COLORS[step + 1u], position - f32(step));
}

// The heat map at `pixel`: the picture in grey, under the color of how many lights its tile lists; the tiles'
// edges darker.
fn lights_per_tile(pixel: vec2<i32>) -> vec3<f32> {
    let picture = min(textureLoad(light_buffer, pixel, 0).rgb, vec3<f32>(1.0));
    let grey = vec3<f32>(dot(picture, LUMINANCE_WEIGHTS));
    let count = tile_light_count(tile_list(vec2<u32>(pixel)));
    var shown = grey;
    if count > 0u {
        shown = mix(grey, heat(count), HEAT_OPACITY);
    }
    let in_tile = vec2<u32>(pixel) % lighting.tile_size;
    let is_edge = any(in_tile == vec2<u32>(0u));
    return select(shown, shown * TILE_EDGE_SHADE, is_edge);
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
    } else if settings.shown == SHOW_LIGHTS_PER_TILE {
        color = lights_per_tile(pixel);
    } else {
        color = layer(pixel);
    }
    // What lies above white is clipped, until tonemapping rolls it off.
    return vec4<f32>(min(color, vec3<f32>(1.0)), 1.0);
}
