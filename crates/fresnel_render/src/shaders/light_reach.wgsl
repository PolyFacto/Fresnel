// Where the frame's point, spot and area lights reach (ADR 0043, ADR 0079), shared by the lighting of surfaces
// (`lighting.wgsl`, `area_light.wgsl`) and of the air (`volumetric_fog.wgsl`): a spot's cone, the fade towards a
// light's range, an area light's lit side, nearest point, luminance and the light it brings the air. Follows
// `light_tiles.wgsl`.

const PI: f32 = 3.14159265358979;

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

// The square of the distance from `position` to the nearest point of the area light `light` of `shape`, what its
// range is measured from; negative behind its lit side, where it lights nothing.
fn area_light_distance_squared(position: vec3<f32>, light: Light, shape: LightShape) -> f32 {
    let half_width = shape.first.xyz;
    let half_height = shape.second.xyz;
    let from_center = position - light.position;
    if dot(from_center, cross(half_width, half_height)) <= 0.0 {
        return -1.0;
    }
    let across = clamp(dot(from_center, half_width) / dot(half_width, half_width), -1.0, 1.0);
    let along = clamp(dot(from_center, half_height) / dot(half_height, half_height), -1.0, 1.0);
    let from_nearest = from_center - half_width * across - half_height * along;
    return dot(from_nearest, from_nearest);
}

// The luminance of the area light `light` of `shape`, candelas per square meter: its intensity along its normal over
// its area, which the cross product of its half sides gives a quarter of.
fn area_light_luminance(light: Light, shape: LightShape) -> vec3<f32> {
    return light.intensity_cd / (4.0 * length(cross(shape.first.xyz, shape.second.xyz)));
}

// The solid angle the triangle of corners `a`, `b`, `c` (from the point seeing it) covers (Van Oosterom and Strackee,
// 1983).
fn triangle_solid_angle(a: vec3<f32>, b: vec3<f32>, c: vec3<f32>) -> f32 {
    let la = length(a);
    let lb = length(b);
    let lc = length(c);
    let across = abs(dot(a, cross(b, c)));
    let along = la * lb * lc + dot(a, b) * lc + dot(a, c) * lb + dot(b, c) * la;
    return 2.0 * atan2(across, along);
}

// The light from all around `point` of the air the area `light` of `shape` brings, integrated over its directions,
// unshadowed: its luminance times the solid angle it covers there, faded from its nearest point.
fn area_light_around(point: vec3<f32>, light: Light, shape: LightShape) -> vec3<f32> {
    let distance_squared = area_light_distance_squared(point, light, shape);
    let range_squared = light.range_m * light.range_m;
    if distance_squared < 0.0 || distance_squared >= range_squared {
        return vec3<f32>(0.0);
    }
    let center = light.position - point;
    let width = shape.first.xyz;
    let height = shape.second.xyz;
    let a = center - width - height;
    let b = center + width - height;
    let c = center + width + height;
    let d = center - width + height;
    let solid_angle = triangle_solid_angle(a, b, c) + triangle_solid_angle(a, c, d);
    return area_light_luminance(light, shape) * (solid_angle * range_fade(distance_squared, range_squared));
}
