// The fog's density field (`fog.rs`, `gpu_fog.rs`, ADR 0080): the volumes carrying `Fog` in view, their shapes and
// blend margins, blended at any point of the world as `fresnel_volumes` blends volumes at the reference point (the
// same distances, fade and order, checked against its Rust by `gpu_fog.rs`' tests), the noise breaking up its height
// and its density (ADR 0082), and the density at a height.
// The height fog of the lighting (`lighting.wgsl`) and the volumetric fog (`volumetric_fog.wgsl`) read it, and the
// optical depth of the mist along the view, which the density's exponential profile gives in closed form.
//
// Reads `fog`, a `Fog` uniform, and `fog_noise`, a 3D texture read through `fog_noise_sampler` (`fog_noise.rs`), which
// the shader including this file declares where it binds them.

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
const NAMES_HEIGHT_VARIATION: u32 = 16u;
const NAMES_DENSITY_VARIATION: u32 = 32u;
const NAMES_SWIRL_SIZE: u32 = 64u;

// The least falloff the density is read with, in meters: a mist ending as a flat sheet, without dividing by zero.
const MIN_FOG_FALLOFF_M: f32 = 0.01;
// The largest exponent the density grows by below its height: e^80, far beyond any light's reach through it, and
// within a float.
const MAX_FOG_EXPONENT: f32 = 80.0;
// Below this rise of a stretch of the view over the falloff, the density is taken as even along it: the closed form
// would divide two nearly equal numbers.
const MIN_FOG_RISE_OVER_FALLOFF: f32 = 1e-4;

// The noise (ADR 0082): Perlin's gradient noise, as Blender's *Noise Texture*, its octaves each half the size of the
// one before and half as strong (Blender's *Lacunarity* 2 and *Roughness* 0.5), each a lookup into `fog_noise`. The
// swirls' size picks the octaves among sizes of whole powers of two, the largest faded in and the smallest faded out
// as it grows: between two powers, never stretched.
// Cells of the noise's lattice across `fog_noise` (`NOISE_CELLS` in `fog_noise.rs`): it repeats every this many.
const NOISE_CELLS: f32 = 8.0;
// The octaves of the swirls at a whole power of two: the swirls, and those half and a quarter as large (Blender's
// *Detail* 2).
const SWIRL_OCTAVES: u32 = 3u;
// How much weaker each octave is than the one before (Blender's *Roughness*).
const SWIRL_ROUGHNESS: f32 = 0.5;
// The least size of the swirls, in meters: above 0 for its logarithm.
const MIN_SWIRL_SIZE_M: f32 = 0.01;
// What the octaves' sum, normalized as Blender's, is multiplied by before being kept within −1 and 1: Blender's
// normalized noise deviates by about 0.18 from its mean; times 2.5, by about 0.45, and about one point in a hundred
// reaches −1, clear at a variation of 1.
const SWIRL_CONTRAST: f32 = 2.5;
// How much each octave is turned from the one twice its size, about the vertical, in radians (the golden angle), and
// moved from it, in cells: so that the octaves, each repeating every `NOISE_CELLS` of its cells, never repeat
// together, nor follow each other.
const OCTAVE_TURN: f32 = 2.3999632;
const OCTAVE_SHIFT: vec3<f32> = vec3<f32>(0.6180340, 0.3819660, 0.7548777);
// Where the noises of the height and of the density lie in the lattice, in cells: apart, so that the one does not
// follow the other.
const HEIGHT_NOISE_SEED: vec3<f32> = vec3<f32>(0.0, 0.0, 0.5);
const DENSITY_NOISE_SEED: vec3<f32> = vec3<f32>(3.7, 5.3, 2.1);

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
    height_variation_m: f32,
    density_variation: f32,
    swirl_size_m: f32,
    unused: vec2<u32>,
}

// The frame's fog (`GpuFog` in `gpu_fog.rs`): the engine's defaults, then the volumes in view, in the order they
// apply.
struct Fog {
    base_color: vec3<f32>,
    base_density: f32,
    base_height_m: f32,
    base_falloff_m: f32,
    count: u32,
    base_height_variation_m: f32,
    base_density_variation: f32,
    base_swirl_size_m: f32,
    unused: vec2<u32>,
    volumes: array<FogVolume, MAX_FOG_VOLUMES>,
}

// The fog at a point (`BlendedFog` in `fog.rs`).
struct FogValues {
    color: vec3<f32>,
    density: f32,
    height_m: f32,
    falloff_m: f32,
    height_variation_m: f32,
    density_variation: f32,
    swirl_size_m: f32,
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

// The fog's fields at `point`: each from the engine's default, moved by each volume in view naming it towards its
// value, by its weight at the point, in the order they apply (`VolumeWeights::blend`).
fn fog_blend_at(point: vec3<f32>) -> FogValues {
    var values = FogValues(
        fog.base_color,
        fog.base_density,
        fog.base_height_m,
        fog.base_falloff_m,
        fog.base_height_variation_m,
        fog.base_density_variation,
        fog.base_swirl_size_m,
    );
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
        if fog_names(volume, NAMES_HEIGHT_VARIATION) {
            values.height_variation_m = fog_mix(values.height_variation_m, volume.height_variation_m, weight);
        }
        if fog_names(volume, NAMES_DENSITY_VARIATION) {
            values.density_variation = fog_mix(values.density_variation, volume.density_variation, weight);
        }
        if fog_names(volume, NAMES_SWIRL_SIZE) {
            values.swirl_size_m = fog_mix(values.swirl_size_m, volume.swirl_size_m, weight);
        }
    }
    return values;
}

// `point` turned about the vertical by `cosine` and `sine` of an angle.
fn fog_turn(point: vec3<f32>, cosine: f32, sine: f32) -> vec3<f32> {
    return vec3<f32>(cosine * point.x - sine * point.y, sine * point.x + cosine * point.y, point.z);
}

// The octave of the noise of `seed` whose swirls are `2^level` meters across, at `turned`, the point turned by the
// octave's angle (`level × OCTAVE_TURN`), in meters: moved by its level, read from `fog_noise`.
fn fog_octave(turned: vec3<f32>, level: f32, seed: vec3<f32>) -> f32 {
    let cells = turned * exp2(-level) + seed + level * OCTAVE_SHIFT;
    return textureSampleLevel(fog_noise, fog_noise_sampler, fract(cells / NOISE_CELLS), 0.0).r;
}

// The noise of `seed` at `point` (meters), in swirls of `swirl_size_m`, from −1 to 1. Its octaves are of sizes of
// whole powers of two: from the power above the swirls' size, faded in as the size grows towards it, down to the
// power `SWIRL_OCTAVES` below it, faded out; each octave as strong as Blender's would be for that size. Normalized so
// that it varies as much at any size: at a whole power of two, Blender's normalized noise, times `SWIRL_CONTRAST`.
fn fog_swirls(point: vec3<f32>, swirl_size_m: f32, seed: vec3<f32>) -> f32 {
    let level = log2(max(swirl_size_m, MIN_SWIRL_SIZE_M));
    let whole = floor(level);
    let between = level - whole;
    var strength = pow(SWIRL_ROUGHNESS, between - 1.0);
    // The point turned by the largest octave's angle, then by each smaller one's, a turn back each.
    let largest_turn = (whole + 1.0) * OCTAVE_TURN;
    var turned = fog_turn(point, cos(largest_turn), sin(largest_turn));
    let back_cosine = cos(OCTAVE_TURN);
    let back_sine = -sin(OCTAVE_TURN);
    var sum = 0.0;
    var squares = 0.0;
    // The sum of the strengths and of their squares at a whole power of two, which Blender normalizes by.
    var whole_sum = 0.0;
    var whole_squares = 0.0;
    for (var octave = 0u; octave <= SWIRL_OCTAVES; octave += 1u) {
        var weight = strength;
        if octave == 0u {
            weight *= between;
        } else if octave == SWIRL_OCTAVES {
            weight *= 1.0 - between;
        }
        if octave < SWIRL_OCTAVES {
            let whole_strength = pow(SWIRL_ROUGHNESS, f32(octave));
            whole_sum += whole_strength;
            whole_squares += whole_strength * whole_strength;
        }
        sum += weight * fog_octave(turned, whole + 1.0 - f32(octave), seed);
        squares += weight * weight;
        strength *= SWIRL_ROUGHNESS;
        turned = fog_turn(turned, back_cosine, back_sine);
    }
    let normalized = sum * sqrt(whole_squares / squares) / whole_sum;
    return clamp(SWIRL_CONTRAST * normalized, -1.0, 1.0);
}

// The noise moving the height of the mist over `point`, in swirls of `swirl_size_m`: over the ground, the same at
// any height.
fn fog_height_noise(point: vec3<f32>, swirl_size_m: f32) -> f32 {
    return fog_swirls(vec3<f32>(point.xy, 0.0), swirl_size_m, HEIGHT_NOISE_SEED);
}

// The noise moving the density of the mist at `point`, in swirls of `swirl_size_m`: in 3D.
fn fog_density_noise(point: vec3<f32>, swirl_size_m: f32) -> f32 {
    return fog_swirls(point, swirl_size_m, DENSITY_NOISE_SEED);
}

// The fog at `point`: its fields blended (`fog_blend_at`), its height moved by its noise (`fog_height_noise`) and its
// density by its own (`fog_density_noise`), where they vary.
fn fog_at(point: vec3<f32>) -> FogValues {
    var values = fog_blend_at(point);
    if values.height_variation_m != 0.0 {
        values.height_m += values.height_variation_m * fog_height_noise(point, values.swirl_size_m);
    }
    if values.density_variation != 0.0 && values.density > 0.0 {
        let noise = fog_density_noise(point, values.swirl_size_m);
        values.density *= max(1.0 + values.density_variation * noise, 0.0);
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
