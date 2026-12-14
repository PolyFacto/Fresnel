// The fog's density field (`fog.rs`, `gpu_fog.rs`, ADR 0080): the volumes carrying `Fog` in view, their shapes and
// blend margins, blended at any point of the world as `fresnel_volumes` blends volumes at the reference point (the
// same distances, fade and order, checked against its Rust by `gpu_fog.rs`' tests), and the density at a height.
// The height fog of the lighting (`lighting.wgsl`) and the volumetric fog (`volumetric_fog.wgsl`) read it, and the
// optical depth of the mist along the view, which the density's exponential profile gives in closed form.
//
// Reads `fog`, a `Fog` uniform, which the shader including this file declares where it binds it.

// The most volumes carrying fog a frame draws (`MAX_FOG_VOLUMES` in `gpu_fog.rs`).
const MAX_FOG_VOLUMES: u32 = 32u;

// A volume's shape (`FogVolume::shape`, `GpuShape` in `gpu_fog.rs`).
const SHAPE_BOX: u32 = 0u;
const SHAPE_CYLINDER: u32 = 1u;
const SHAPE_SPHERE: u32 = 2u;
const SHAPE_EVERYWHERE: u32 = 3u;

// The fields a volume names (`FogVolume::named`, `NAMES_*` in `gpu_fog.rs`).
const NAMES_DENSITY: u32 = 1u;
const NAMES_HEIGHT: u32 = 2u;
const NAMES_FALLOFF: u32 = 4u;
const NAMES_COLOR: u32 = 8u;

// The least falloff the density is read with, in meters: a mist ending as a flat sheet, without dividing by zero.
const MIN_FOG_FALLOFF_M: f32 = 0.01;
// The largest exponent the density grows by below its height: e^80, far beyond any light's reach through it, and
// within a float.
const MAX_FOG_EXPONENT: f32 = 80.0;
// Below this rise of a stretch of the view over the falloff, the density is taken as even along it: the closed form
// would divide two nearly equal numbers.
const MIN_FOG_RISE_OVER_FALLOFF: f32 = 1e-4;

// A volume carrying fog (`GpuFogVolume` in `gpu_fog.rs`).
struct FogVolume {
    // Where it stands, in meters.
    position: vec3<f32>,
    // `SHAPE_*`.
    shape: u32,
    // A box's half size along its own axes; a cylinder's radius (`x`) and half height (`z`); a sphere's radius (`x`).
    extent: vec3<f32>,
    // Its blend margin beyond its shape, in meters.
    margin_m: f32,
    // A box's own x axis (`xy`) and y axis (`zw`) on the ground: where its heading turns them.
    axes: vec4<f32>,
    // What it names of `Fog`, as `named` says.
    color: vec3<f32>,
    density: f32,
    height_m: f32,
    falloff_m: f32,
    // The fields it names: `NAMES_*`.
    named: u32,
    unused: u32,
}

// The frame's fog (`GpuFog` in `gpu_fog.rs`): the engine's defaults, then the volumes in view, in the order they
// apply.
struct Fog {
    base_color: vec3<f32>,
    base_density: f32,
    base_height_m: f32,
    base_falloff_m: f32,
    count: u32,
    unused: u32,
    volumes: array<FogVolume, MAX_FOG_VOLUMES>,
}

// The fog at a point (`BlendedFog` in `fog.rs`).
struct FogValues {
    color: vec3<f32>,
    density: f32,
    height_m: f32,
    falloff_m: f32,
}

// How far `point` lies outside the shape of `volume`, in meters: 0 inside or on its surface
// (`VolumeShape::distance`).
fn fog_volume_distance(volume: FogVolume, point: vec3<f32>) -> f32 {
    let offset = point - volume.position;
    if volume.shape == SHAPE_BOX {
        let local = vec3<f32>(dot(offset.xy, volume.axes.xy), dot(offset.xy, volume.axes.zw), offset.z);
        return length(max(abs(local) - volume.extent, vec3<f32>(0.0)));
    }
    if volume.shape == SHAPE_CYLINDER {
        let across = max(length(offset.xy) - volume.extent.x, 0.0);
        let along = max(abs(offset.z) - volume.extent.z, 0.0);
        return length(vec2<f32>(across, along));
    }
    if volume.shape == SHAPE_SPHERE {
        return max(length(offset) - volume.extent.x, 0.0);
    }
    return 0.0;
}

// How much `point` stands in `volume`, from 0 to 1: 1 inside its shape, then a smoothstep down to 0 across its
// margin (`Volume::weight`).
fn fog_volume_weight(volume: FogVolume, point: vec3<f32>) -> f32 {
    if volume.shape == SHAPE_EVERYWHERE {
        return 1.0;
    }
    let distance = fog_volume_distance(volume, point);
    if distance <= 0.0 {
        return 1.0;
    }
    if volume.margin_m <= 0.0 {
        return 0.0;
    }
    let across = min(distance / volume.margin_m, 1.0);
    return 1.0 - across * across * (3.0 - 2.0 * across);
}

// `value` moved towards `towards` by `weight`, as `Mix` for `f32` does, `towards` exactly at 1.
fn fog_mix(value: f32, towards: f32, weight: f32) -> f32 {
    return towards * weight + value * (1.0 - weight);
}

fn fog_mix_color(value: vec3<f32>, towards: vec3<f32>, weight: f32) -> vec3<f32> {
    return towards * weight + value * (1.0 - weight);
}

// Whether `volume` names the field of `flag`.
fn fog_names(volume: FogVolume, flag: u32) -> bool {
    return (volume.named & flag) != 0u;
}

// The fog at `point`: each field from the engine's default, moved by each volume in view naming it towards its
// value, by its weight at the point, in the order they apply (`VolumeWeights::blend`).
fn fog_at(point: vec3<f32>) -> FogValues {
    var values = FogValues(fog.base_color, fog.base_density, fog.base_height_m, fog.base_falloff_m);
    for (var index = 0u; index < fog.count; index += 1u) {
        let volume = fog.volumes[index];
        let weight = fog_volume_weight(volume, point);
        if weight <= 0.0 {
            continue;
        }
        if fog_names(volume, NAMES_DENSITY) {
            values.density = fog_mix(values.density, volume.density, weight);
        }
        if fog_names(volume, NAMES_HEIGHT) {
            values.height_m = fog_mix(values.height_m, volume.height_m, weight);
        }
        if fog_names(volume, NAMES_FALLOFF) {
            values.falloff_m = fog_mix(values.falloff_m, volume.falloff_m, weight);
        }
        if fog_names(volume, NAMES_COLOR) {
            values.color = fog_mix_color(values.color, volume.color, weight);
        }
    }
    return values;
}

// The falloff of `values` the density is read with: `MIN_FOG_FALLOFF_M` at least.
fn fog_falloff(values: FogValues) -> f32 {
    return max(values.falloff_m, MIN_FOG_FALLOFF_M);
}

// The density of the fog of `values` at the height `z`, per meter: `density × exp(−(z − height_m) / falloff_m)`; 0
// without fog, never infinite.
fn fog_density(values: FogValues, z: f32) -> f32 {
    if values.density <= 0.0 {
        return 0.0;
    }
    let exponent = min((values.height_m - z) / fog_falloff(values), MAX_FOG_EXPONENT);
    return values.density * exp(exponent);
}

// The optical depth of the fog of `values` along the view from far above down to the height `z`, the view going down
// by `elevation_sine` per meter: `density × falloff / sin(elevation) × exp(−(z − height_m) / falloff)`.
fn fog_depth_above(values: FogValues, z: f32, elevation_sine: f32) -> f32 {
    return fog_density(values, z) * fog_falloff(values) / elevation_sine;
}

// The optical depth of the fog of `values` along a stretch of the view `length_m` long, its lower end at the height
// `low_z`, its upper end `rise_m` higher: what `fog_depth_above` gives between both ends, written so that it neither
// overflows below the mist's height nor divides by zero along a level view.
fn fog_stretch_depth(values: FogValues, low_z: f32, rise_m: f32, length_m: f32) -> f32 {
    let rise = max(rise_m, 0.0) / fog_falloff(values);
    var share = 1.0 - 0.5 * rise;
    if rise > MIN_FOG_RISE_OVER_FALLOFF {
        share = (1.0 - exp(-rise)) / rise;
    }
    return fog_density(values, low_z) * share * length_m;
}
