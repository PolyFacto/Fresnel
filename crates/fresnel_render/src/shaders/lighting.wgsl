// Deferred lighting (`lighting_pass.rs`, ADR 0043): each pixel of the G-buffer lit by the ambient light of its place
// (`ambient_light.wgsl`, ADR 0084), the directional light and the point, spot and area lights its tile lists
// (ADR 0044, ADR 0079), physically based (metallic and roughness: GGX, Smith, Schlick's Fresnel, Lambert), plus its
// emission, into the light buffer,
// multiplied by the exposure; the directional light and the lights casting shadows are kept off what is hidden from
// them, as the shadow mask says (`shadow_mask.wgsl`); polished surfaces reflect what the screen-space reflections
// found (`reflection_gather.wgsl`, ADR 0084), the ambient light elsewhere; then veiled by the fog of the volumes (ADR 0080,
// `fog_density.wgsl`): read from the volumetric fog's cells where they were lit this frame (`volumetric_fog.wgsl`),
// otherwise in closed form, the height fog. Follows `view.wgsl`, `octahedral.wgsl`, `screen_triangle.wgsl`,
// `gbuffer.wgsl`, `light_records.wgsl`, `light_tiles.wgsl`, `light_reach.wgsl`, `shadow_settings.wgsl`,
// `shadow_edges.wgsl`, `shadow_mask.wgsl`, `volume_shape.wgsl`, `fog_density.wgsl`, `ambient_light.wgsl`,
// `fog_grid.wgsl` and `fog_light.wgsl`; `area_light.wgsl` follows it.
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
// The area lights' tables are bound at bindings 4 and 5 (`area_light.wgsl`), read through this sampler, which reads
// the volumetric fog's cells too.
@group(2) @binding(6)
var linear_sampler: sampler;
// The frame's fog: the volumes carrying it in view (`fog_density.wgsl`).
@group(2) @binding(7)
var<uniform> fog: Fog;
// The volumetric fog's grid, the depths it spans and what its cells send towards the camera
// (`volumetric_fog.wgsl`).
@group(2) @binding(8)
var<uniform> fog_grid: FogGrid;
@group(2) @binding(9)
var<storage, read> fog_span: FogSpan;
@group(2) @binding(10)
var fog_accumulated: texture_3d<f32>;
// The noise breaking the fog up, and its sampler, repeating it (`fog_density.wgsl`).
@group(2) @binding(11)
var fog_noise: texture_3d<f32>;
@group(2) @binding(12)
var fog_noise_sampler: sampler;
// The screen-space reflections (`reflection_pass.rs`): their light, times the exposure, and in alpha how much of the
// environment's reflection it stands for; one texel standing for nothing while they are off.
@group(2) @binding(13)
var reflections: texture_2d<f32>;
// The frame's ambient light: the scene's and the volumes carrying one in view (`ambient_light.wgsl`).
@group(2) @binding(14)
var<uniform> ambient: Ambient;
// Where the shadows are bound
// (`shadow_mask.wgsl`), after the frame's lights.
const SHADOW_MASK_GROUP: u32 = 3u;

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

// What a light brings a pixel: the luminance its surface sends to the camera, and the light it brings the air just
// before the surface from all around (an illuminance with no cosine), which lights the volumetric fog there. A
// surface facing away from a light hides it from that air too.
struct PixelLight {
    luminance: vec3<f32>,
    in_air: vec3<f32>,
}

// What the area `light` of `shape` brings `surface` at `position`, `mask` being the pixel's shadow mask; its light in
// the air only when the volumetric fog reads it.
fn area_pixel_light(
    surface: Shading,
    position: vec3<f32>,
    light: Light,
    shape: LightShape,
    mask: ShadowMask,
) -> PixelLight {
    let luminance = area_light(surface, position, light, shape, mask);
    if fog_grid.is_enabled == 0u || !faces(surface, normalize(light.position - position)) {
        return PixelLight(luminance, vec3<f32>(0.0));
    }
    let visibility = shadow_visibility(mask, light_shadow_slot(light));
    return PixelLight(luminance, area_light_around(position, light, shape) * visibility);
}

// What the light of index `index` brings `surface` at `position`, `mask` being the pixel's shadow mask: a point
// light, a spot light (the point light its cone masks) or, `has_area_lights`, an area light.
fn light_at(
    surface: Shading,
    position: vec3<f32>,
    index: u32,
    mask: ShadowMask,
    has_area_lights: bool,
) -> PixelLight {
    let none = PixelLight(vec3<f32>(0.0), vec3<f32>(0.0));
    let light = lights[index];
    let kind = light_kind(light);
    if has_area_lights && kind == LIGHT_AREA {
        return area_pixel_light(surface, position, light, light_shapes[index], mask);
    }
    let to_light = light.position - position;
    let distance_squared = dot(to_light, to_light);
    let range_squared = light.range_m * light.range_m;
    if distance_squared >= range_squared {
        return none;
    }
    let near_squared = max(distance_squared, MIN_LIGHT_DISTANCE_SQUARED_M2);
    let direction = to_light * inverseSqrt(near_squared);
    if !faces(surface, direction) {
        return none;
    }
    var cone = 1.0;
    if kind == LIGHT_SPOT {
        cone = spot_cone(light_shapes[index], direction);
        if cone <= 0.0 {
            return none;
        }
    }
    let visibility = shadow_visibility(mask, light_shadow_slot(light));
    let fade = range_fade(distance_squared, range_squared);
    let illuminance = light.intensity_cd * (fade * cone * visibility) / near_squared;
    return PixelLight(direct_light(surface, direction, illuminance), illuminance);
}

// What the directional light brings `surface`, `mask` being the pixel's shadow mask.
fn sun_light(surface: Shading, mask: ShadowMask) -> PixelLight {
    let direction = lighting.sun_direction.xyz;
    if !faces(surface, direction) || all(lighting.sun_illuminance.rgb == vec3<f32>(0.0)) {
        return PixelLight(vec3<f32>(0.0), vec3<f32>(0.0));
    }
    let illuminance = lighting.sun_illuminance.rgb * shadow_visibility(mask, lighting.sun_shadow_slot);
    return PixelLight(direct_light(surface, direction, illuminance), illuminance);
}

// The illuminance from the sky and the ground of `around` of a surface facing `direction`, blended over directions
// within `blur` of the horizon: all of them (1) for a matte surface, a narrow band for a polished reflection.
fn hemisphere(around: AmbientLight, direction: vec3<f32>, blur: f32) -> vec3<f32> {
    let sky_share = saturate(0.5 + 0.5 * direction.z / blur);
    return mix(around.ground_illuminance, around.sky_illuminance, sky_share);
}

// What the screen-space reflections found for `pixel`: the luminance its surface reflects, and in alpha how much of
// the environment's reflection it stands for, 0 where no ray found anything or while they are off.
fn screen_reflection(pixel: vec2<i32>) -> vec4<f32> {
    let last = vec2<i32>(textureDimensions(reflections)) - 1;
    let found = textureLoad(reflections, min(pixel, last), 0);
    return vec4<f32>(found.rgb / lighting.exposure, found.a);
}

// Luminance sent to the camera by `surface`, shown at `pixel`, under the ambient light `around` it, `occlusion` of it
// reaching the surface: what it scatters, and what it reflects of its environment, which is what the screen-space
// reflections found where they found something (the occlusion then says nothing: the ray saw what stands there), the
// ambient light elsewhere.
fn ambient_light(surface: Shading, around: AmbientLight, occlusion: f32, pixel: vec2<i32>) -> vec3<f32> {
    let diffuse = surface.diffuse_color / PI * hemisphere(around, surface.normal, 1.0) * occlusion;
    let reflected = reflect(-surface.to_view, surface.normal);
    // Uniform sky and ground: their luminance is their illuminance over π.
    let sky_and_ground = hemisphere(around, reflected, max(surface.alpha, SHARPEST_HORIZON)) / PI * occlusion;
    let found = screen_reflection(pixel);
    let environment = mix(sky_and_ground, found.rgb, found.a);
    let fit = surface.roughness * ENVIRONMENT_FIT_C0 + ENVIRONMENT_FIT_C1;
    let fresnel = min(fit.x * fit.x, exp2(ENVIRONMENT_FIT_FRESNEL * surface.normal_dot_view)) * fit.x + fit.y;
    let scale_bias = ENVIRONMENT_FIT_SCALE * fresnel + fit.zw;
    let specular = environment * (surface.reflectance * scale_bias.x + scale_bias.y);
    return diffuse + specular;
}

// `luminance`, sent towards the camera from `at`, as it reaches the camera through the height fog of the volumes
// there (ADR 0080): the mist's optical depth from far above down to `at`, along the view, has a closed form, the
// camera being orthographic: `density × falloff / sin(elevation) × exp(−(z − height) / falloff)`, from the fog's
// values at `at`. What the mist takes out of the light, it replaces by what it scatters of the ambient light `around`
// `at`: the sky and the ground, uniform, seen from inside the mist, times its color. Nothing changes without fog
// volumes in view.
fn height_fog(luminance: vec3<f32>, at: vec3<f32>, around: AmbientLight) -> vec3<f32> {
    if fog.count == 0u {
        return luminance;
    }
    let values = fog_at(at);
    let transmittance = exp(-fog_depth_above(values, at.z, view_elevation_sine()));
    return mix(values.color * mist_ambient_radiance(around), luminance, transmittance);
}

// The light the mist above the volumetric fog's grid scatters towards the camera, per unit of what it scatters: that
// of the ambient light `around` it and the directional light's, which nothing shadows above what the frame shows. The
// other lights' are left out: what lights stand more than the grid's headroom above everything in view light of the
// mist is not found.
fn mist_open_air_radiance(around: AmbientLight) -> vec3<f32> {
    return mist_ambient_radiance(around) + lighting.sun_illuminance.rgb * ISOTROPIC_PHASE;
}

// `exposed`, the light sent towards the camera from `at` times the exposure, as it reaches the camera through the
// volumetric fog, `at` showing at `uv` of the screen (0 to 1 across it and down it), of depth buffer value `depth`.
// Above the grid, the height fog's closed form, lit by the ambient light there and the directional light, unshadowed;
// then the grid, read a little in front of the surface (`fog_surface_slices`), where the cells it blends lie above
// it, filtered across the slices so that nothing steps from one to the next; then, from that point down to `at`, the
// mist lit as the surface is (`in_air`, the lights' light there, shadowed as the pixel, and the ambient light
// `around` it), through the fog's values at `at`, in closed form: the same as the height fog where only the ambient
// light lights the mist, and the fog is the same along the way. The mist lying on a floor, most of it within that
// stretch, so gets the floor's light and shadows to the pixel, not the cells'.
fn volumetric_fog(
    exposed: vec3<f32>,
    in_air: vec3<f32>,
    at: vec3<f32>,
    uv: vec2<f32>,
    depth: f32,
    around: AmbientLight,
) -> vec3<f32> {
    let span = fog_span;
    let slices = f32(fog_grid.cells.z);
    let slice = clamp(fog_slice_of(span, depth), 0.0, slices);
    let read_slice = max(slice - fog_surface_slices(span), 0.0);
    let read_at = (read_slice + 0.5) / slices;
    let top = world_position(uv, vec2<f32>(1.0), span.near);
    let top_values = fog_at(top);
    let above = exp(-fog_depth_above(top_values, top.z, view_elevation_sine()));
    let open_air = mist_open_air_radiance(ambient_at(top));
    let above_light = top_values.color * open_air * (lighting.exposure * (1.0 - above));
    let before = textureSampleLevel(fog_accumulated, linear_sampler, vec3<f32>(fog_grid_position(uv), read_at), 0.0);
    let start = world_position(uv, vec2<f32>(1.0), fog_slice_depth(span, read_slice));
    let values = fog_at(at);
    let through = exp(-fog_stretch_depth(values, at.z, start.z - at.z, distance(start, at)));
    let mist_light = values.color * (mist_ambient_radiance(around) + in_air * ISOTROPIC_PHASE) * lighting.exposure;
    let near_surface = mist_light * (1.0 - through) + exposed * through;
    return above_light + above * (before.rgb + before.a * near_surface);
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
    var lit = sun_light(shaded, mask);
    let around = ambient_at(at);
    lit.luminance += surface.emission + ambient_light(shaded, around, surface.ambient_occlusion, pixel);
    if lighting.culls_lights != 0u {
        // The lights the tile lists, in the order of `lights`: the sum is the same as over every light.
        let list = tile_list(vec2<u32>(pixel));
        let count = min(tile_light_count(list), lighting.max_lights_per_tile);
        for (var rank = 0u; rank < count; rank += 1u) {
            let light = light_at(shaded, at, tile_light(list, rank), mask, has_area_lights);
            lit.luminance += light.luminance;
            lit.in_air += light.in_air;
        }
    } else {
        for (var index = 0u; index < lighting.light_count; index += 1u) {
            let light = light_at(shaded, at, index, mask, has_area_lights);
            lit.luminance += light.luminance;
            lit.in_air += light.in_air;
        }
    }
    if fog_grid.is_enabled != 0u {
        let exposed = lit.luminance * lighting.exposure;
        return vec4<f32>(volumetric_fog(exposed, lit.in_air, at, position.xy / size, depth, around), 1.0);
    }
    return vec4<f32>(height_fog(lit.luminance, at, around) * lighting.exposure, 1.0);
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
