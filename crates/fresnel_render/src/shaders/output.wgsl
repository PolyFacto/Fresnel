// The frame's image (`output_pass.rs`): the light buffer blended with its bloom, through the tonemapper, or for the
// debug view, the lights per tile, a layer of the G-buffer or the bloom alone; dithered for the 8-bit surface.
// Follows `octahedral.wgsl`, `screen_triangle.wgsl`, `gbuffer.wgsl`, `light_tiles.wgsl`, `tonemapping.wgsl` and
// `filters.wgsl`.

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
    // The tonemapper: a `TONEMAP_*` of `tonemapping.wgsl`.
    tonemapping: u32,
    // The share of the light the bloom replaces: 0 when it is off.
    bloom_intensity: f32,
    // What turns the bloom's finest level, the sum of its levels, into their average.
    bloom_level_scale: f32,
}

@group(0) @binding(1)
var<uniform> settings: Settings;
// The frame's lighting and the lights each tile lists (`gpu_lights.rs`), for the heat map; the point lights,
// binding 3, are not read.
@group(0) @binding(2)
var<uniform> lighting: Lighting;
@group(0) @binding(4)
var<storage, read> tile_lights: array<u32>;
// The bloom's finest level, holding the sum of every level (`bloom_pass.rs`), and the sampler blending its texels.
@group(0) @binding(5)
var bloom: texture_2d<f32>;
@group(0) @binding(6)
var bloom_sampler: sampler;

// `OutputView` in `output_pass.rs`: the picture, the light alone and the lights per tile come from the light
// buffer and its bloom; 9, the emission, is the layer shown when no other is.
const SHOW_PICTURE: u32 = 0u;
const SHOW_LIGHT_ALONE: u32 = 1u;
const SHOW_LIGHTS_PER_TILE: u32 = 2u;
const SHOW_ALBEDO: u32 = 3u;
const SHOW_NORMAL: u32 = 4u;
const SHOW_DEPTH: u32 = 5u;
const SHOW_ROUGHNESS: u32 = 6u;
const SHOW_METALLIC: u32 = 7u;
const SHOW_AMBIENT_OCCLUSION: u32 = 8u;
const SHOW_BLOOM: u32 = 10u;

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

// The sRGB transfer function's linear segment near black, its power above, and how it joins the two.
const SRGB_LINEAR_LIMIT: f32 = 0.0031308;
const SRGB_ENCODED_LIMIT: f32 = 0.04045;
const SRGB_LINEAR_SLOPE: f32 = 12.92;
const SRGB_GAMMA: f32 = 2.4;
const SRGB_OFFSET: f32 = 0.055;
// The steps between black and white of the surface's 8-bit channels, which the dithering's noise spans.
const SURFACE_STEPS: f32 = 255.0;
// PCG's multiplier, increment and output multiplier (Jarzynski and Olano, "Hash Functions for GPU Rendering",
// 2020), hashing a pixel into noise.
const PCG_MULTIPLIER: u32 = 747796405u;
const PCG_INCREMENT: u32 = 2891336453u;
const PCG_OUTPUT_MULTIPLIER: u32 = 277803737u;
// PCG's output permutation (RXS-M-XS): the top bits choosing a shift, its base, and the final shift.
const PCG_SELECT_SHIFT: u32 = 28u;
const PCG_BASE_SHIFT: u32 = 4u;
const PCG_FINAL_SHIFT: u32 = 22u;
// Bits of a hash.
const HASH_BITS: u32 = 32u;
// Bits of a hash a noise value keeps: as many as a float's mantissa holds exactly.
const NOISE_BITS: u32 = 24u;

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

// The sRGB encoding of `linear`, from 0 to 1: what the surface stores.
fn srgb_encode(linear: vec3<f32>) -> vec3<f32> {
    let curved = (1.0 + SRGB_OFFSET) * pow(linear, vec3<f32>(1.0 / SRGB_GAMMA)) - SRGB_OFFSET;
    return select(curved, linear * SRGB_LINEAR_SLOPE, linear <= vec3<f32>(SRGB_LINEAR_LIMIT));
}

// The linear color of the sRGB-encoded `encoded`, from 0 to 1.
fn srgb_decode(encoded: vec3<f32>) -> vec3<f32> {
    let curved = pow((encoded + SRGB_OFFSET) / (1.0 + SRGB_OFFSET), vec3<f32>(SRGB_GAMMA));
    return select(curved, encoded / SRGB_LINEAR_SLOPE, encoded <= vec3<f32>(SRGB_ENCODED_LIMIT));
}

// PCG's hash of `value`.
fn pcg(value: u32) -> u32 {
    let state = value * PCG_MULTIPLIER + PCG_INCREMENT;
    let word = ((state >> ((state >> PCG_SELECT_SHIFT) + PCG_BASE_SHIFT)) ^ state) * PCG_OUTPUT_MULTIPLIER;
    return (word >> PCG_FINAL_SHIFT) ^ word;
}

// A value from 0 to 1 of `hash`, evenly spread.
fn unit_noise(hash: u32) -> f32 {
    return f32(hash >> (HASH_BITS - NOISE_BITS)) / f32(1u << NOISE_BITS);
}

// `color`, linear from 0 to 1, with noise of one 8-bit step at most added to its sRGB encoding at `pixel`: the
// surface's rounding then breaks gradients' bands into grain too fine to see. Two even noises sum to a
// triangular one, whose grain does not vary with the color. Black and white stay exact.
fn dither(color: vec3<f32>, pixel: vec2<i32>) -> vec3<f32> {
    let first = pcg(u32(pixel.x) + pcg(u32(pixel.y)));
    let second = pcg(first);
    let noise = (unit_noise(first) + unit_noise(second) - 1.0) / SURFACE_STEPS;
    let encoded = srgb_encode(color);
    // Fades near black and white, so that they never turn grey.
    let room = min(encoded, 1.0 - encoded) * SURFACE_STEPS;
    return srgb_decode(saturate(encoded + noise * min(room, vec3<f32>(1.0))));
}

// The bloom at `pixel`: the average of its levels, brought up to the screen by the tent filter.
fn bloom_at(pixel: vec2<i32>) -> vec3<f32> {
    let uv = (vec2<f32>(pixel) + 0.5) / vec2<f32>(textureDimensions(light_buffer));
    return tent(bloom, bloom_sampler, uv) * settings.bloom_level_scale;
}

// The light buffer at `pixel`, blended with its bloom: the light spread around kept, not added.
fn bloomed(pixel: vec2<i32>) -> vec3<f32> {
    let light = textureLoad(light_buffer, pixel, 0).rgb;
    if settings.bloom_intensity <= 0.0 {
        // The levels hold an earlier frame's bloom, or nothing.
        return light;
    }
    return mix(light, bloom_at(pixel), settings.bloom_intensity);
}

// The light buffer at `pixel`, with its bloom, as the screen shows it.
fn tonemapped(pixel: vec2<i32>) -> vec3<f32> {
    return tonemap(bloomed(pixel), settings.tonemapping);
}

// The heat map at `pixel`: the picture in grey, under the color of how many lights its tile lists; the tiles'
// edges darker.
fn lights_per_tile(pixel: vec2<i32>) -> vec3<f32> {
    let grey = vec3<f32>(luminance(tonemapped(pixel)));
    let count = tile_light_count(tile_list(vec2<u32>(pixel)));
    var shown = grey;
    if count > 0u {
        shown = mix(grey, heat(count), HEAT_OPACITY);
    }
    let in_tile = vec2<u32>(pixel) % lighting.tile_size;
    let is_edge = any(in_tile == vec2<u32>(0u));
    return select(shown, shown * TILE_EDGE_SHADE, is_edge);
}

// The bloom alone at `pixel`, as the screen shows it: black when it is off.
fn bloom_alone(pixel: vec2<i32>) -> vec3<f32> {
    if settings.bloom_intensity <= 0.0 {
        return vec3<f32>(0.0);
    }
    return tonemap(bloom_at(pixel), settings.tonemapping);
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
            return tonemap(surface.emission * settings.exposure, settings.tonemapping);
        }
    }
}

@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(position.xy);
    var color: vec3<f32>;
    if settings.shown == SHOW_PICTURE || settings.shown == SHOW_LIGHT_ALONE {
        color = tonemapped(pixel);
    } else if settings.shown == SHOW_LIGHTS_PER_TILE {
        color = lights_per_tile(pixel);
    } else if settings.shown == SHOW_BLOOM {
        color = bloom_alone(pixel);
    } else {
        color = layer(pixel);
    }
    return vec4<f32>(dither(saturate(color), pixel), 1.0);
}
