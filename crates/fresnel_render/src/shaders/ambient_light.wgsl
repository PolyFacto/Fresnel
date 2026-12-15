// The ambient light by place (`ambient_light.rs`, `gpu_ambient.rs`, ADR 0084): the scene's ambient light and the
// volumes carrying one in view, blended at any point of the world as `fresnel_volumes` blends volumes at the reference
// point (checked against its Rust by `gpu_ambient.rs`' tests). The lighting (`lighting.wgsl`) lights each pixel by the
// ambient light of its place, and the volumetric fog (`volumetric_fog.wgsl`) each cell of mist by its own. Follows
// `light_reach.wgsl` and `volume_shape.wgsl`.
//
// Reads `ambient`, an `Ambient` uniform, which the shader including this file declares where it binds it.

// The most volumes carrying an ambient light a frame draws (`MAX_AMBIENT_VOLUMES` in `gpu_ambient.rs`).
const MAX_AMBIENT_VOLUMES: u32 = 32u;

// The fields a volume names (`AmbientVolume::named`, `NAMES_*` in `gpu_ambient.rs`).
const NAMES_SKY: u32 = 1u;
const NAMES_GROUND: u32 = 2u;
const NAMES_ILLUMINANCE: u32 = 4u;

// A volume carrying an ambient light (`GpuAmbientVolume` in `gpu_ambient.rs`).
struct AmbientVolume {
    shape: VolumeShape,
    // What it names of `AmbientLight`, as `named` says.
    sky: vec3<f32>,
    // The fields it names: `NAMES_*`.
    named: u32,
    ground: vec3<f32>,
    illuminance_lux: f32,
}

// The frame's ambient light (`GpuAmbient` in `gpu_ambient.rs`): what every point starts from (the engine's defaults,
// then the scene's light), then the volumes in view, in the order they apply.
struct Ambient {
    base_sky: vec3<f32>,
    count: u32,
    base_ground: vec3<f32>,
    base_illuminance_lux: f32,
    volumes: array<AmbientVolume, MAX_AMBIENT_VOLUMES>,
}

// The ambient light at a point: the illuminance of a surface facing up from the sky, and of one facing down from the
// ground, lux, per color component.
struct AmbientLight {
    sky_illuminance: vec3<f32>,
    ground_illuminance: vec3<f32>,
}

// The ambient light at `point`: each of its fields (the sky's color, the ground's, the illuminance) from the frame's
// base, moved by each volume in view naming it towards its value, by its weight at the point, in the order they
// apply (`AmbientLight::blend_into`); the colors then given the illuminance.
fn ambient_at(point: vec3<f32>) -> AmbientLight {
    var sky = ambient.base_sky;
    var ground = ambient.base_ground;
    var illuminance_lux = ambient.base_illuminance_lux;
    for (var index = 0u; index < ambient.count; index += 1u) {
        let volume = ambient.volumes[index];
        let weight = volume_weight(volume.shape, point);
        if weight <= 0.0 {
            continue;
        }
        if (volume.named & NAMES_SKY) != 0u {
            sky = volume_mix_color(sky, volume.sky, weight);
        }
        if (volume.named & NAMES_GROUND) != 0u {
            ground = volume_mix_color(ground, volume.ground, weight);
        }
        if (volume.named & NAMES_ILLUMINANCE) != 0u {
            illuminance_lux = volume_mix(illuminance_lux, volume.illuminance_lux, weight);
        }
    }
    return AmbientLight(sky * illuminance_lux, ground * illuminance_lux);
}

// The light a mist scatters towards the camera from the ambient light `around` it, per unit of what it scatters: the
// mean radiance of a sky and a ground of uniform radiance (their illuminance over π) over the sphere, an isotropic
// mist scattering it evenly.
fn mist_ambient_radiance(around: AmbientLight) -> vec3<f32> {
    return (around.sky_illuminance + around.ground_illuminance) / (2.0 * PI);
}
