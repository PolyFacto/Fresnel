// Deferred lighting (`lighting_pass.rs`, ADR 0043): each pixel of the G-buffer lit by the ambient light, the
// directional light and the point, spot and area lights its tile lists (ADR 0044, ADR 0079), physically based
// (metallic and roughness: GGX, Smith, Schlick's Fresnel, Lambert), plus its emission, into the light buffer,
// multiplied by the exposure; the directional light and the lights casting shadows are kept off what is hidden from
// them, as the shadow mask says (`shadow_mask.wgsl`); then veiled by the height fog of the volumes where each pixel
// lies (ADR 0080, `fog_density.wgsl`). Follows `view.wgsl`, `octahedral.wgsl`, `screen_triangle.wgsl`,
// `gbuffer.wgsl`, `light_tiles.wgsl`, `shadow_settings.wgsl`, `shadow_edges.wgsl`, `shadow_mask.wgsl` and
// `fog_density.wgsl`; `area_light.wgsl` follows it.
//
// Units: lights give illuminance (lux), surfaces send luminance (candelas per square meter) towards the camera.
//
// Two entry points: `fragment_main` for frames without area lights, `fragment_main_with_area_lights` for the others.
// The GPU compiles each apart: the first, without the area lights' code, keeps the registers of point and spot lights
// only, and runs as many pixels at once as before area lights (docs/performance.md).

@group(2) @binding(0)
var<uniform> lighting: Lighting;
@group(2) @binding(1)
var<storage, read> lights: array<Light>;
// Each light's shape, at its index in `lights`: read for spots and area lights only.
@group(2) @binding(2)
var<storage, read> light_shapes: array<LightShape>;
@group(2) @binding(3)
var<storage, read> tile_lights: array<u32>;
// The area lights' tables are bound at bindings 4 to 6 (`area_light.wgsl`).
// The frame's fog: the volumes carrying it in view (`fog_density.wgsl`).
@group(2) @binding(7)
var<uniform> fog: Fog;
// Where the shadows are bound
// (`shadow_mask.wgsl`), after the frame's lights.
const SHADOW_MASK_GROUP: u32 = 3u;

const PI: f32 = 3.14159265358979;

// Roughness below which GGX's highlight becomes a speck too small to stay steady: polished, not mirror-like.
const MIN_ROUGHNESS: f32 = 0.045;
// Reflectance of non-metals facing the viewer: 4 %, that of most of them (stone, wood, skin, plastic).
const DIELECTRIC_REFLECTANCE: f32 = 0.04;
// Squared meters below which a surface is taken as this near a point or spot light: 1 cm, so that no light is infinite
// at its center.
const MIN_LIGHT_DISTANCE_SQUARED_M2: f32 = 0.0001;
// Smallest cosine between the normal and the view: surfaces seen edge-on keep a finite highlight.
const MIN_NORMAL_DOT_VIEW: f32 = 0.0001;
// How sharp the horizon between sky and ground shows in the reflections of the most polished surfaces: the
// reflected direction's height over which it blends.
const SHARPEST_HORIZON: f32 = 0.05;

// Karis's fit of the environment's reflection integrated over GGX ("Physically Based Shading on Mobile", 2014):
// the scale and bias of the reflectance, from the roughness and the angle of view.
const ENVIRONMENT_FIT_C0: vec4<f32> = vec4<f32>(-1.0, -0.0275, -0.572, 0.022);
const ENVIRONMENT_FIT_C1: vec4<f32> = vec4<f32>(1.0, 0.0425, 1.04, -0.04);
const ENVIRONMENT_FIT_FRESNEL: f32 = -9.28;
const ENVIRONMENT_FIT_SCALE: vec2<f32> = vec2<f32>(-1.04, 1.04);
// The least sine of the camera's elevation the height fog is seen through: a camera looking along the horizon sees
// through as much mist as one 0.6° above it, not through endless mist.
const MIN_VIEW_ELEVATION_SINE: f32 = 0.01;

// A surface as lighting sees it.
struct Shading {
    // World-space unit normal.
    normal: vec3<f32>,
    // Towards the camera, a unit direction.
    to_view: vec3<f32>,
    normal_dot_view: f32,
    // What the surface scatters: the base color of non-metals, nothing for metals.
    diffuse_color: vec3<f32>,
    // Reflectance facing the viewer: 4 % for non-metals, the base color for metals.
    reflectance: vec3<f32>,
    roughness: f32,
    // GGX's alpha: the roughness squared.
    alpha: f32,
}

fn shading(surface: Surface) -> Shading {
    let to_view = -view.forward.xyz;
    let roughness = max(surface.roughness, MIN_ROUGHNESS);
    return Shading(
        surface.normal,
        to_view,
        max(dot(surface.normal, to_view), MIN_NORMAL_DOT_VIEW),
        surface.albedo * (1.0 - surface.metallic),
        mix(vec3<f32>(DIELECTRIC_REFLECTANCE), surface.albedo, surface.metallic),
        roughness,
        roughness * roughness,
    );
}

// GGX's distribution of microfacet normals: how many face `normal_dot_half`.
fn ggx_distribution(normal_dot_half: f32, alpha: f32) -> f32 {
    let alpha_squared = alpha * alpha;
    let f = (normal_dot_half * alpha_squared - normal_dot_half) * normal_dot_half + 1.0;
    return alpha_squared / (PI * f * f);
}

// Smith's visibility, height-correlated, for GGX: how many microfacets neither the light nor the viewer sees
// hidden, divided by the cosines of the microfacet model's denominator.
fn smith_visibility(normal_dot_view: f32, normal_dot_light: f32, alpha: f32) -> f32 {
    let alpha_squared = alpha * alpha;
    let view_term = normal_dot_light
        * sqrt(normal_dot_view * normal_dot_view * (1.0 - alpha_squared) + alpha_squared);
    let light_term = normal_dot_view
        * sqrt(normal_dot_light * normal_dot_light * (1.0 - alpha_squared) + alpha_squared);
    return 0.5 / (view_term + light_term);
}

// Schlick's Fresnel: reflectance rising to 1 at grazing angles.
fn schlick_fresnel(reflectance: vec3<f32>, view_dot_half: f32) -> vec3<f32> {
    let grazing = pow(1.0 - view_dot_half, 5.0);
    return reflectance + (1.0 - reflectance) * grazing;
}

// Whether light from `to_light` falls on the side of `surface` the camera sees.
fn faces(surface: Shading, to_light: vec3<f32>) -> bool {
    return dot(surface.normal, to_light) > 0.0;
}

// Luminance sent to the camera by `surface` under light from `to_light` (a unit direction) of `illuminance` on a
// surface facing it.
fn direct_light(surface: Shading, to_light: vec3<f32>, illuminance: vec3<f32>) -> vec3<f32> {
    if !faces(surface, to_light) {
        return vec3<f32>(0.0);
    }
    let normal_dot_light = dot(surface.normal, to_light);
    let half_way = normalize(surface.to_view + to_light);
    let normal_dot_half = max(dot(surface.normal, half_way), 0.0);
    let view_dot_half = max(dot(surface.to_view, half_way), 0.0);
    let specular = ggx_distribution(normal_dot_half, surface.alpha)
        * smith_visibility(surface.normal_dot_view, normal_dot_light, surface.alpha)
        * schlick_fresnel(surface.reflectance, view_dot_half);
    let diffuse = surface.diffuse_color / PI;
    return (diffuse + specular) * illuminance * normal_dot_light;
}

// How much of the light casting shadows in `channel` reaches a pixel of shadow mask `mask`: all of it for
// `NO_SHADOW`.
fn shadow_visibility(mask: vec4<f32>, channel: u32) -> f32 {
    if channel == NO_SHADOW {
        return 1.0;
    }
    return mask[channel];
}

// The share of its light a spot of `shape` lets out towards `-direction` (from the light, a unit vector): Blender's
// edge (`SpotCone::mask` in `light.rs`).
fn spot_cone(shape: LightShape, direction: vec3<f32>) -> f32 {
    let edge = saturate((dot(shape.first.xyz, -direction) - shape.first.w) * shape.second.x);
    return edge * edge * (3.0 - 2.0 * edge);
}

// The fade of a light reaching `range_squared` at `distance_squared` from it: inverse square, faded smoothly to
// nothing at the range (Karis, "Real Shading in Unreal Engine 4", 2013), squared.
fn range_fade(distance_squared: f32, range_squared: f32) -> f32 {
    let reach = distance_squared / range_squared;
    let fade = saturate(1.0 - reach * reach);
    return fade * fade;
}

// Luminance sent to the camera by `surface`, at `position`, under the light of index `index`, `mask` being the
// pixel's shadow mask: a point light, a spot light (the point light its cone masks) or, `has_area_lights`, an area
// light.
fn light_at(
    surface: Shading,
    position: vec3<f32>,
    index: u32,
    mask: vec4<f32>,
    has_area_lights: bool,
) -> vec3<f32> {
    let light = lights[index];
    let kind = light_kind(light);
    if has_area_lights && kind == LIGHT_AREA {
        return area_light(surface, position, light, light_shapes[index], mask);
    }
    let to_light = light.position - position;
    let distance_squared = dot(to_light, to_light);
    let range_squared = light.range_m * light.range_m;
    if distance_squared >= range_squared {
        return vec3<f32>(0.0);
    }
    let near_squared = max(distance_squared, MIN_LIGHT_DISTANCE_SQUARED_M2);
    let direction = to_light * inverseSqrt(near_squared);
    if !faces(surface, direction) {
        return vec3<f32>(0.0);
    }
    var cone = 1.0;
    if kind == LIGHT_SPOT {
        cone = spot_cone(light_shapes[index], direction);
        if cone <= 0.0 {
            return vec3<f32>(0.0);
        }
    }
    let visibility = shadow_visibility(mask, light_shadow_channel(light));
    let fade = range_fade(distance_squared, range_squared);
    let illuminance = light.intensity_cd * (fade * cone * visibility) / near_squared;
    return direct_light(surface, direction, illuminance);
}

// Luminance sent to the camera by `surface` under the directional light, `mask` being the pixel's shadow mask.
fn sun_light(surface: Shading, mask: vec4<f32>) -> vec3<f32> {
    let direction = lighting.sun_direction.xyz;
    if !faces(surface, direction) || all(lighting.sun_illuminance.rgb == vec3<f32>(0.0)) {
        return vec3<f32>(0.0);
    }
    let visibility = shadow_visibility(mask, lighting.sun_shadow_channel);
    return direct_light(surface, direction, lighting.sun_illuminance.rgb * visibility);
}

// The illuminance from the sky and the ground of a surface facing `direction`, blended over directions within
// `blur` of the horizon: all of them (1) for a matte surface, a narrow band for a polished reflection.
fn hemisphere(direction: vec3<f32>, blur: f32) -> vec3<f32> {
    let sky_share = saturate(0.5 + 0.5 * direction.z / blur);
    return mix(lighting.ground_illuminance.rgb, lighting.sky_illuminance.rgb, sky_share);
}

// Luminance sent to the camera by `surface` under the ambient light, `occlusion` of it reaching the surface.
fn ambient_light(surface: Shading, occlusion: f32) -> vec3<f32> {
    let diffuse = surface.diffuse_color / PI * hemisphere(surface.normal, 1.0);
    let reflected = reflect(-surface.to_view, surface.normal);
    // Uniform sky and ground: their luminance is their illuminance over π.
    let environment = hemisphere(reflected, max(surface.alpha, SHARPEST_HORIZON)) / PI;
    let fit = surface.roughness * ENVIRONMENT_FIT_C0 + ENVIRONMENT_FIT_C1;
    let fresnel = min(fit.x * fit.x, exp2(ENVIRONMENT_FIT_FRESNEL * surface.normal_dot_view)) * fit.x + fit.y;
    let scale_bias = ENVIRONMENT_FIT_SCALE * fresnel + fit.zw;
    let specular = environment * (surface.reflectance * scale_bias.x + scale_bias.y);
    return (diffuse + specular) * occlusion;
}

// `luminance`, sent towards the camera from `at`, as it reaches the camera through the height fog of the volumes
// there (ADR 0080): the mist's optical depth from far above down to `at`, along the view, has a closed form, the
// camera being orthographic: `density × falloff / sin(elevation) × exp(−(z − height) / falloff)`, from the fog's
// values at `at`. What the mist takes out of the light, it replaces by the ambient light it scatters: the sky and the
// ground, uniform, seen from inside the mist, times its color. Nothing changes without fog volumes in view.
fn height_fog(luminance: vec3<f32>, at: vec3<f32>) -> vec3<f32> {
    if fog.count == 0u {
        return luminance;
    }
    let values = fog_at(at);
    let elevation_sine = max(-view.forward.z, MIN_VIEW_ELEVATION_SINE);
    let optical_depth = fog_density(values, at.z) * fog_falloff(values) / elevation_sine;
    let transmittance = exp(-optical_depth);
    // The mean radiance of a sky and a ground of uniform radiance (their illuminance over π), over the sphere.
    let ambient = (lighting.sky_illuminance.rgb + lighting.ground_illuminance.rgb) / (2.0 * PI);
    return mix(values.color * ambient, luminance, transmittance);
}

// The light buffer's value at `position`, a pixel's center; `has_area_lights` if the frame has some.
fn lit_pixel(position: vec4<f32>, has_area_lights: bool) -> vec4<f32> {
    let pixel = vec2<i32>(position.xy);
    let depth = load_depth(pixel);
    if depth >= FAR_DEPTH {
        return vec4<f32>(lighting.clear_color.rgb, 1.0);
    }
    var surface = load_surface(pixel);
    if lighting.shows_light_alone != 0u {
        surface.albedo = vec3<f32>(1.0);
        surface.emission = vec3<f32>(0.0);
    }
    let shaded = shading(surface);
    let size = vec2<f32>(textureDimensions(depth_target));
    let at = world_position(position.xy, size, depth);
    let mask = shadow_mask(pixel, depth);
    var luminance = surface.emission + ambient_light(shaded, surface.ambient_occlusion);
    luminance += sun_light(shaded, mask);
    if lighting.culls_lights != 0u {
        // The lights the tile lists, in the order of `lights`: the sum is the same as over every light.
        let list = tile_list(vec2<u32>(pixel));
        let count = min(tile_light_count(list), lighting.max_lights_per_tile);
        for (var rank = 0u; rank < count; rank += 1u) {
            luminance += light_at(shaded, at, tile_light(list, rank), mask, has_area_lights);
        }
    } else {
        for (var index = 0u; index < lighting.light_count; index += 1u) {
            luminance += light_at(shaded, at, index, mask, has_area_lights);
        }
    }
    return vec4<f32>(height_fog(luminance, at) * lighting.exposure, 1.0);
}

// The lighting of a frame without area lights.
@fragment
fn fragment_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return lit_pixel(position, false);
}

// The lighting of a frame with area lights.
@fragment
fn fragment_main_with_area_lights(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return lit_pixel(position, true);
}
