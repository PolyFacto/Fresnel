// The frame's image (`output_pass.rs`): the light buffer blended with its bloom, graded (`grading.wgsl`), through
// the tonemapper, or for the debug view, the shadows, the lights per tile, a layer of the G-buffer, the bloom or the
// screen-space reflections alone;
// grained and dithered for the 8-bit surface, or sRGB-encoded for the edge anti-aliasing. Follows `octahedral.wgsl`,
// `screen_triangle.wgsl`, `gbuffer.wgsl`, `light_records.wgsl`, `light_tiles.wgsl`, `tonemapping.wgsl`,
// `filters.wgsl`, `dither.wgsl`, `grading.wgsl`, `film_grain.wgsl`, `thickness.wgsl`, `shadow_settings.wgsl`,
// `shadow_edges.wgsl` and `shadow_mask.wgsl`.

// The lit image, multiplied by the exposure (`lighting_pass.rs`).
@group(0) @binding(0)
var light_buffer: texture_2d<f32>;

// `OutputSettings` in `output_pass.rs`.
struct Settings {
    // The depth buffer's value at the camera's target.
    target_depth: f32,
    // How much the depth buffer's value grows per meter along the view.
    depth_per_meter: f32,
    // What the image shows: a `DebugView`.
    shown: u32,
    // Multiplies luminance into the value shown (`Exposure::scale`).
    exposure: f32,
    // The tonemapper: a `TONEMAP_*` of `tonemapping.wgsl`.
    tonemapping: u32,
    // The share of the light the bloom replaces: 0 when it is off.
    bloom_intensity: f32,
    // What turns the bloom's finest level, the sum of its levels, into their average.
    bloom_level_scale: f32,
    // The frame's grading.
    grading: Grading,
}

@group(0) @binding(1)
var<uniform> settings: Settings;
// The frame's lighting and the lights each tile lists (`gpu_lights.rs`), for the heat map.
@group(0) @binding(2)
var<uniform> lighting: Lighting;
@group(0) @binding(3)
var<storage, read> tile_lights: array<u32>;
// The bloom's finest level, holding the sum of every level (`bloom_pass.rs`), and the sampler blending its texels.
@group(0) @binding(4)
var bloom: texture_2d<f32>;
@group(0) @binding(5)
var bloom_sampler: sampler;
// The screen-space reflections (`reflection_pass.rs`): their light, times the exposure, and in alpha how much of the
// environment's reflection it stands for; one texel standing for nothing while they are off.
@group(0) @binding(6)
var reflections: texture_2d<f32>;
// Where the shadows are bound (`shadow_mask.wgsl`), after the G-buffer, then the film grain (`film_grain.wgsl`).
const SHADOW_MASK_GROUP: u32 = 2u;
const FILM_GRAIN_GROUP: u32 = 3u;

// `DebugView` in `output_pass.rs`: the picture, the light alone, the shadows, the volumes and the decals (the
// picture, under the renderer's lines) and the lights per tile come from the light buffer and its bloom; 13, the
// emission, is the layer shown when no other is.
const SHOW_PICTURE: u32 = 0u;
const SHOW_LIGHT_ALONE: u32 = 1u;
const SHOW_SHADOWS: u32 = 2u;
const SHOW_VOLUMES: u32 = 3u;
const SHOW_DECALS: u32 = 4u;
const SHOW_LIGHTS_PER_TILE: u32 = 5u;
const SHOW_ALBEDO: u32 = 6u;
const SHOW_NORMAL: u32 = 7u;
const SHOW_DEPTH: u32 = 8u;
const SHOW_THICKNESS: u32 = 9u;
const SHOW_ROUGHNESS: u32 = 10u;
const SHOW_METALLIC: u32 = 11u;
const SHOW_AMBIENT_OCCLUSION: u32 = 12u;
const SHOW_BLOOM: u32 = 14u;
const SHOW_MOTION: u32 = 15u;
const SHOW_REFLECTIONS: u32 = 16u;

// The colors the lights' shadows show in, slot after slot in turn (`SHADOW_SLOT_COLORS` in `output_pass.rs`).
const SLOT_COLORS: array<vec3<f32>, 8> = array<vec3<f32>, 8>(
    vec3<f32>(1.0, 0.3, 0.3),
    vec3<f32>(0.3, 1.0, 0.3),
    vec3<f32>(0.3, 0.5, 1.0),
    vec3<f32>(1.0, 0.9, 0.2),
    vec3<f32>(1.0, 0.4, 1.0),
    vec3<f32>(0.3, 1.0, 1.0),
    vec3<f32>(1.0, 0.6, 0.2),
    vec3<f32>(0.6, 0.4, 1.0),
);
// The stripes marking the places where lights are left without their shadows (`CROWDED` in
// `shadow_settings.wgsl`): screen pixels from one to the next, and their color.
const CROWDED_STRIPE_SPACING: i32 = 8;
const CROWDED_COLOR: vec3<f32> = vec3<f32>(1.0, 0.0, 0.0);
// The shadows view's picture in grey, lifted from black so that the shadows show even in the dark: its least
// shade.
const SHADOW_VIEW_FLOOR: f32 = 0.35;

// Meters of thickness the thickness view shows as white, from black for none.
const THICKNESS_VIEW_M: f32 = 2.0;
// What the thickness view shows where the thickness is unknown.
const UNKNOWN_THICKNESS_COLOR: vec3<f32> = vec3<f32>(1.0, 0.0, 1.0);

// Pixels of motion a frame that the motion view shows at full color, from grey for none.
const MOTION_VIEW_PIXELS: f32 = 4.0;

// What the reflections view shows where no ray found anything.
const NO_REFLECTION_SHADE: f32 = 0.18;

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

// The light buffer at `pixel`, with its bloom, graded: where the corners lie at a distance of 1 from the center,
// for the vignette, whatever the screen's shape.
fn graded(pixel: vec2<i32>) -> vec3<f32> {
    let size = vec2<f32>(textureDimensions(light_buffer));
    let from_center = (vec2<f32>(pixel) + 0.5 - 0.5 * size) / (0.5 * length(size));
    return grade(settings.grading, bloomed(pixel), from_center);
}

// The light buffer at `pixel`, with its bloom, graded, as the screen shows it.
fn tonemapped(pixel: vec2<i32>) -> vec3<f32> {
    return tonemap(graded(pixel), settings.tonemapping);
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

// The shadows view at `pixel`: the picture in grey, lifted, tinted by each light's shadow in its slot's color, the
// tints multiplying where shadows overlap; striped in red where lights are left without their shadows.
fn shadows_shown(pixel: vec2<i32>) -> vec3<f32> {
    let grey = mix(SHADOW_VIEW_FLOOR, 1.0, saturate(luminance(tonemapped(pixel))));
    let depth = load_depth(pixel);
    var mask = ShadowMask(vec4<f32>(1.0), NO_SLOTS);
    if depth < FAR_DEPTH {
        mask = shadow_mask(pixel, depth);
    }
    var shown = vec3<f32>(grey);
    for (var channel = 0u; channel < SHADOW_CHANNELS; channel += 1u) {
        let slot = slot_of(mask.slots, channel);
        if slot != NO_SLOT {
            shown *= mix(SLOT_COLORS[slot % 8u], vec3<f32>(1.0), mask.visibility[channel]);
        }
    }
    if (mask.slots & CROWDED) != 0u && (pixel.x + pixel.y) % CROWDED_STRIPE_SPACING == 0 {
        shown = CROWDED_COLOR;
    }
    return shown;
}

// The bloom alone at `pixel`, as the screen shows it: black when it is off.
fn bloom_alone(pixel: vec2<i32>) -> vec3<f32> {
    if settings.bloom_intensity <= 0.0 {
        return vec3<f32>(0.0);
    }
    return tonemap(bloom_at(pixel), settings.tonemapping);
}

// The screen-space reflections alone at `pixel`, as the screen shows them: grey where no ray found anything.
fn reflections_alone(pixel: vec2<i32>) -> vec3<f32> {
    let last = vec2<i32>(textureDimensions(reflections)) - 1;
    let found = textureLoad(reflections, min(pixel, last), 0);
    return mix(vec3<f32>(NO_REFLECTION_SHADE), tonemap(found.rgb, settings.tonemapping), found.a);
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
        case SHOW_THICKNESS: {
            let stored = load_thickness(pixel);
            if stored == UNKNOWN_THICKNESS {
                return UNKNOWN_THICKNESS_COLOR;
            }
            return vec3<f32>(decode_thickness(stored, 0.0) / THICKNESS_VIEW_M);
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
        case SHOW_MOTION: {
            let pixels = load_motion(pixel) * vec2<f32>(textureDimensions(normal_target));
            let shade = clamp(pixels / MOTION_VIEW_PIXELS, vec2<f32>(-1.0), vec2<f32>(1.0)) * 0.5 + 0.5;
            return vec3<f32>(shade, 0.5);
        }
        default: {
            return tonemap(surface.emission * settings.exposure, settings.tonemapping);
        }
    }
}

// What the frame shows at `pixel`, linear from 0 to 1: the picture, or the debug view.
fn shown(pixel: vec2<i32>) -> vec3<f32> {
    if settings.shown == SHOW_PICTURE || settings.shown == SHOW_LIGHT_ALONE || settings.shown == SHOW_VOLUMES
        || settings.shown == SHOW_DECALS {
        return saturate(tonemapped(pixel));
    } else if settings.shown == SHOW_SHADOWS {
        return saturate(shadows_shown(pixel));
    } else if settings.shown == SHOW_LIGHTS_PER_TILE {
        return saturate(lights_per_tile(pixel));
    } else if settings.shown == SHOW_BLOOM {
        return saturate(bloom_alone(pixel));
    } else if settings.shown == SHOW_REFLECTIONS {
        return saturate(reflections_alone(pixel));
    }
    return saturate(layer(pixel));
}

// The frame's image into the surface, grained and dithered: without edge anti-aliasing.
@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(position.xy);
    return vec4<f32>(dither_encoded(grained(srgb_encode(shown(pixel)), pixel), pixel), 1.0);
}

// The frame's image sRGB-encoded, for the edge anti-aliasing to smooth (`anti_aliasing_pass.rs`): it compares and
// blends colors as the eye sees them, then dithers them into the surface.
@fragment
fn fragment_encoded(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(srgb_encode(shown(vec2<i32>(position.xy))), 1.0);
}
