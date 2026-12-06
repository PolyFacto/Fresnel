// The metallic-roughness PBR model, as glTF, which lights the opaque pixels of the sprites, in the
// lighting pass (`lighting.wgsl`), and their semi-transparent pixels (`sprite.wgsl`), alike, and
// weighs the reflections (`reflections.wgsl`). It is put before the source of these shaders
// (`SPRITE_SHADER` in `pass.rs`, `LIGHTING_SHADER` in `lighting.rs` and `REFLECTION_SHADER` in
// `reflections.rs`).
//
// The directions are in the space of the camera: `x` to the right of the screen, `y` up the
// screen, `z` towards the camera. The camera is orthographic: the direction towards it is `+z`
// at every pixel.
//
// The ambient light is a hemisphere: the sky above, the ground below (`AmbientLight` in
// `ambient.rs`). The diffuse light a surface gets from it is exact for a Lambertian surface. The
// light a surface reflects comes from its mirror direction, from a horizon that the roughness
// widens, weighed by the analytic approximation of the split sum of Karis, without a texture.
// The ambient occlusion darkens both. Where the screen-space reflections (`reflections.wgsl`)
// find what an opaque pixel reflects, it replaces the light of the ambient light from its mirror
// direction, weighed alike.
//
// The dynamic lights (`lights.wgsl`) light a surface from one direction each, by the BRDF of
// glTF: the GGX distribution, the height-correlated visibility of Smith and the Fresnel of
// Schlick for the reflection, and Lambert for the diffuse light. The ambient occlusion does not
// darken them.

// The ambient light of the frame: `AmbientUniform` in `lighting.rs`.
struct Ambient {
    // The linear colour of the sky, times the intensity, then 0.
    sky: vec4<f32>,
    // The linear colour of the ground, times the intensity, then 0.
    ground: vec4<f32>,
    // The direction up of the world, in the space of the camera, then 0.
    up: vec4<f32>,
}

// The direction towards the camera, at every pixel.
const TOWARDS_CAMERA: vec3<f32> = vec3<f32>(0.0, 0.0, 1.0);
// The reflectance at normal incidence of the surfaces that are not metallic: 4%, as in glTF.
const DIELECTRIC_REFLECTANCE: f32 = 0.04;
// The smallest cosine between the normal and the direction towards the camera: a normal seen
// edge-on, or facing away, keeps a finite reflection.
const MIN_FACING: f32 = 1.0e-4;
// A normal read shorter than this one, such as the middle grey of a map, faces the camera.
const MIN_NORMAL_LENGTH: f32 = 1.0e-3;
// How far below and above the horizon a mirror sees the ground fade into the sky, in cosine of
// its direction with the direction up. A fully rough surface sees the whole hemisphere mixed, as
// its diffuse light.
const MIRROR_HORIZON: f32 = 0.05;
// The coefficients of the analytic approximation of the split sum, from "Physically Based
// Shading on Mobile", Brian Karis, Epic Games, 2014.
const SPLIT_SUM_ROUGH: vec4<f32> = vec4<f32>(-1.0, -0.0275, -0.572, 0.022);
const SPLIT_SUM_SMOOTH: vec4<f32> = vec4<f32>(1.0, 0.0425, 1.04, -0.04);
const SPLIT_SUM_FALLOFF: f32 = -9.28;
const SPLIT_SUM_SLOPE: vec2<f32> = vec2<f32>(-1.04, 1.04);
const PI: f32 = 3.14159265358979;
// The smallest roughness of the dynamic lights: a perfect mirror would reflect a light of one
// point into a single pixel, infinitely bright. The one of Filament.
const MIN_ROUGHNESS: f32 = 0.045;
// The smallest length of the sum of the direction towards a light and towards the camera, when
// they are opposite.
const MIN_HALF_LENGTH: f32 = 1.0e-4;

// The normal encoded by the texel `texel` of a normal map, or of the normals of the lighting
// pass: each component, from -1 to 1, stored from 0 to 1 (`normal_map_texel` in `material.rs`).
fn decode_normal(texel: vec3<f32>) -> vec3<f32> {
    let normal = texel * 2.0 - 1.0;
    let size = length(normal);
    if size < MIN_NORMAL_LENGTH {
        return TOWARDS_CAMERA;
    }
    return normal / size;
}

// The texel that encodes `normal`, a unit vector, for the normals of the lighting pass.
fn encode_normal(normal: vec3<f32>) -> vec3<f32> {
    return normal * 0.5 + 0.5;
}

// The light of the ambient light from the direction `direction`, seen through a horizon of
// `horizon`: the sky above it, the ground below it, and a mix of both across it.
fn hemisphere(ambient: Ambient, direction: vec3<f32>, horizon: f32) -> vec3<f32> {
    let sky = clamp(0.5 + 0.5 * dot(direction, ambient.up.xyz) / horizon, 0.0, 1.0);
    return mix(ambient.ground.rgb, ambient.sky.rgb, sky);
}

// The share of the light from its mirror direction that a surface of reflectance `reflectance`
// at normal incidence and of `roughness` reflects, seen at `facing`, the cosine between its
// normal and the direction towards the camera.
fn reflected_share(reflectance: vec3<f32>, roughness: f32, facing: f32) -> vec3<f32> {
    let r = roughness * SPLIT_SUM_ROUGH + SPLIT_SUM_SMOOTH;
    let a004 = min(r.x * r.x, exp2(SPLIT_SUM_FALLOFF * facing)) * r.x + r.y;
    let scale_bias = SPLIT_SUM_SLOPE * a004 + r.zw;
    return reflectance * scale_bias.x + scale_bias.y;
}

// The reflectance at normal incidence of a surface of `albedo`, the linear colour of its image,
// and of `metallic`.
fn reflectance_of(albedo: vec3<f32>, metallic: f32) -> vec3<f32> {
    return mix(vec3<f32>(DIELECTRIC_REFLECTANCE), albedo, metallic);
}

// The share of the light from its mirror direction that a pixel of `albedo`, the linear colour
// of its image, of `normal`, in the space of the camera, and of `orm`, the ambient occlusion,
// the roughness and the metallic of its ORM map, reflects towards the camera, before the ambient
// occlusion.
fn mirror_share(albedo: vec3<f32>, normal: vec3<f32>, orm: vec3<f32>) -> vec3<f32> {
    let facing = max(dot(normal, TOWARDS_CAMERA), MIN_FACING);
    return reflected_share(reflectance_of(albedo, orm.b), orm.g, facing);
}

// The light of the ambient light that a surface of `normal`, in the space of the camera, and of
// `roughness` reflects from around its mirror direction: what the screen-space reflections
// (`reflections.wgsl`) replace where they find what the surface reflects.
fn mirror_ambient(ambient: Ambient, normal: vec3<f32>, roughness: f32) -> vec3<f32> {
    let mirror = reflect(-TOWARDS_CAMERA, normal);
    let horizon = mix(MIRROR_HORIZON, 1.0, roughness);
    return hemisphere(ambient, mirror, horizon);
}

// The light a pixel of `albedo`, `normal` and `orm`, as in `mirror_share`, sends towards the
// camera, lit by `ambient`.
fn ambient_light(ambient: Ambient, albedo: vec3<f32>, normal: vec3<f32>, orm: vec3<f32>) -> vec3<f32> {
    let occlusion = orm.r;
    let metallic = orm.b;
    let reflected = mirror_share(albedo, normal, orm);
    // A Lambertian surface gets from the hemisphere the light of the direction of its normal,
    // seen through the widest horizon.
    let diffuse = albedo * (1.0 - metallic) * (1.0 - reflected) * hemisphere(ambient, normal, 1.0);
    let specular = reflected * mirror_ambient(ambient, normal, orm.g);
    return (diffuse + specular) * occlusion;
}

// The light a pixel of `albedo`, `normal` and `orm`, as in `mirror_share`, sends towards the
// camera, lit from the direction `to_light`, of length 1, by a light of `radiance`.
//
// The radiance of a light is the one that makes a white Lambertian surface facing it look
// white: π times the radiance of physics, as the lights of Unity and of Godot.
fn direct_light(
    albedo: vec3<f32>,
    normal: vec3<f32>,
    orm: vec3<f32>,
    to_light: vec3<f32>,
    radiance: vec3<f32>,
) -> vec3<f32> {
    let lit = dot(normal, to_light);
    if lit <= 0.0 {
        return vec3<f32>(0.0);
    }
    let roughness = max(orm.g, MIN_ROUGHNESS);
    let metallic = orm.b;
    let facing = max(dot(normal, TOWARDS_CAMERA), MIN_FACING);
    let sum = to_light + TOWARDS_CAMERA;
    let half_vector = sum / max(length(sum), MIN_HALF_LENGTH);
    let normal_half = max(dot(normal, half_vector), 0.0);
    let camera_half = max(dot(TOWARDS_CAMERA, half_vector), 0.0);
    let alpha = roughness * roughness;
    let alpha2 = alpha * alpha;
    let spread = normal_half * normal_half * (alpha2 - 1.0) + 1.0;
    let distribution = alpha2 / (PI * spread * spread);
    let visibility = 0.5 / (lit * sqrt(facing * facing * (1.0 - alpha2) + alpha2)
        + facing * sqrt(lit * lit * (1.0 - alpha2) + alpha2));
    let reflectance = reflectance_of(albedo, metallic);
    let grazing = 1.0 - camera_half;
    let grazing2 = grazing * grazing;
    let fresnel = reflectance + (1.0 - reflectance) * (grazing2 * grazing2 * grazing);
    let specular = fresnel * distribution * visibility;
    let diffuse = (1.0 - fresnel) * (1.0 - metallic) * albedo / PI;
    return (diffuse + specular) * radiance * (PI * lit);
}
