// Area lights (`AreaLight` in `light.rs`, ADR 0079): rectangles lit on one side. Their diffuse light is the exact
// form factor of the rectangle; their reflection, linearly transformed cosines (Heitz, Dupuy, Hill and Neubelt,
// "Real-Time Polygonal-Light Shading with Linearly Transformed Cosines", 2016) read from tables fitted to the
// engine's BRDF by `fresnel_tools ltc-fit` (`ltc/`, `AREA_LIGHT_TABLES` in `lighting_pass.rs`). Follows
// `lighting.wgsl`.

// The tables, rows by roughness, columns by √(1 − cos θ) of the view. The matrices: each one's inverse divided by
// its middle value, which leaves its first row's first and last values, then its last row's. The amplitudes: the
// reflection's magnitude, Fresnel taken as 1, then the part of it Fresnel's rise at grazing angles weighs.
@group(2) @binding(4)
var area_light_matrices: texture_2d<f32>;
@group(2) @binding(5)
var area_light_amplitudes: texture_2d<f32>;
@group(2) @binding(6)
var area_light_sampler: sampler;

// Cells along each side of the tables (`TABLE_SIZE` in `fresnel_tools`' `ltc/table.rs`).
const AREA_LIGHT_TABLE_SIZE: f32 = 64.0;
// Squared length below which the view, projected on a surface, is taken as along its normal: any tangent will do,
// the reflection being round there.
const MIN_TANGENT_SQUARED: f32 = 1e-8;

// What the tables give for a surface: the inverse of the matrix turning a cosine distribution into the shape of its
// reflection, in its tangent frame; the reflection's magnitude, and the part of it Fresnel's rise weighs.
struct ReflectionLobe {
    inverse: mat3x3<f32>,
    magnitude: f32,
    fresnel: f32,
}

// The reflection lobe of `surface`, filtered between the tables' cells.
fn reflection_lobe(surface: Shading) -> ReflectionLobe {
    let cell = vec2<f32>(sqrt(1.0 - surface.normal_dot_view), surface.roughness) * (AREA_LIGHT_TABLE_SIZE - 1.0);
    let uv = (cell + 0.5) / AREA_LIGHT_TABLE_SIZE;
    let matrix = textureSampleLevel(area_light_matrices, area_light_sampler, uv, 0.0);
    let amplitude = textureSampleLevel(area_light_amplitudes, area_light_sampler, uv, 0.0);
    let inverse = mat3x3<f32>(
        vec3<f32>(matrix.x, 0.0, matrix.z),
        vec3<f32>(0.0, 1.0, 0.0),
        vec3<f32>(matrix.y, 0.0, matrix.w),
    );
    return ReflectionLobe(inverse, amplitude.x, amplitude.y);
}

// What turns a vector of the world into the tangent frame of `surface`, the tables': X towards the view along the
// surface, Z its normal.
fn tangent_frame(surface: Shading) -> mat3x3<f32> {
    var towards_view = surface.to_view - surface.normal * dot(surface.normal, surface.to_view);
    if dot(towards_view, towards_view) < MIN_TANGENT_SQUARED {
        let other = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), abs(surface.normal.x) > 0.5);
        towards_view = cross(surface.normal, other);
    }
    let tangent = normalize(towards_view);
    return transpose(mat3x3<f32>(tangent, cross(surface.normal, tangent), surface.normal));
}

// The integral of the cosine around +Z over the arc from `a` to `b`, seen from the origin, times 2π.
fn edge_integral(a: vec3<f32>, b: vec3<f32>) -> f32 {
    let normal = cross(a, b);
    let sine = length(normal);
    if sine <= 0.0 {
        return 0.0;
    }
    return atan2(sine, dot(a, b)) * normal.z / sine;
}

// Where the edges of a polygon cross the horizon: going below it, then coming back above it.
struct HorizonCrossings {
    exit: vec3<f32>,
    entry: vec3<f32>,
}

// The edge integral of the part of the edge from `a` to `b` above the horizon, noting where it crosses it into
// `crossings`.
fn clipped_edge(a: vec3<f32>, b: vec3<f32>, crossings: ptr<function, HorizonCrossings>) -> f32 {
    let is_a_above = a.z >= 0.0;
    let is_b_above = b.z >= 0.0;
    if is_a_above && is_b_above {
        return edge_integral(a, b);
    }
    if !is_a_above && !is_b_above {
        return 0.0;
    }
    let crossing = mix(a, b, a.z / (a.z - b.z));
    if is_a_above {
        (*crossings).exit = crossing;
        return edge_integral(a, crossing);
    }
    (*crossings).entry = crossing;
    return edge_integral(crossing, b);
}

// The share of a cosine lobe around +Z the quad of corners `a`, `b`, `c` and `d` (in turn, from the shaded point)
// covers, clipped to the horizon: from 0 to 1. A convex quad crosses the horizon twice at most; the edge along it
// closes what is left.
fn quad_form_factor(a: vec3<f32>, b: vec3<f32>, c: vec3<f32>, d: vec3<f32>) -> f32 {
    var crossings = HorizonCrossings(vec3<f32>(0.0), vec3<f32>(0.0));
    var sum = clipped_edge(a, b, &crossings);
    sum += clipped_edge(b, c, &crossings);
    sum += clipped_edge(c, d, &crossings);
    sum += clipped_edge(d, a, &crossings);
    sum += edge_integral(crossings.exit, crossings.entry);
    return abs(sum) / (2.0 * PI);
}

// Luminance sent to the camera by `surface`, at `position`, under the area `light` of `shape`, `mask` being the
// pixel's shadow mask.
fn area_light(
    surface: Shading,
    position: vec3<f32>,
    light: Light,
    shape: LightShape,
    mask: vec4<f32>,
) -> vec3<f32> {
    let half_width = shape.first.xyz;
    let half_height = shape.second.xyz;
    // Facing the lit side, a quarter of the rectangle's area long.
    let lit_side = cross(half_width, half_height);
    let from_center = position - light.position;
    if dot(from_center, lit_side) <= 0.0 {
        return vec3<f32>(0.0);
    }
    // The range is measured from the rectangle's nearest point.
    let across = clamp(dot(from_center, half_width) / dot(half_width, half_width), -1.0, 1.0);
    let along = clamp(dot(from_center, half_height) / dot(half_height, half_height), -1.0, 1.0);
    let from_nearest = from_center - half_width * across - half_height * along;
    let distance_squared = dot(from_nearest, from_nearest);
    let range_squared = light.range_m * light.range_m;
    if distance_squared >= range_squared {
        return vec3<f32>(0.0);
    }
    // The corners from the shaded point, in its tangent frame.
    let frame = tangent_frame(surface);
    let center = frame * -from_center;
    let width = frame * half_width;
    let height = frame * half_height;
    let a = center - width - height;
    let b = center + width - height;
    let c = center + width + height;
    let d = center - width + height;
    let lobe = reflection_lobe(surface);
    let diffuse = surface.diffuse_color * quad_form_factor(a, b, c, d);
    let reflected = quad_form_factor(lobe.inverse * a, lobe.inverse * b, lobe.inverse * c, lobe.inverse * d);
    // Schlick's Fresnel over the lobe: the reflectance where Fresnel does not rise, 1 where it does.
    let reflectance = surface.reflectance * (lobe.magnitude - lobe.fresnel) + lobe.fresnel;
    let luminance = light.intensity_cd / (4.0 * length(lit_side));
    let visibility = shadow_visibility(mask, light_shadow_channel(light));
    let fade = range_fade(distance_squared, range_squared);
    return luminance * (fade * visibility) * (diffuse + reflectance * reflected);
}
