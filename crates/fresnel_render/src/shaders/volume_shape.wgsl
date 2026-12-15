// The volumes' shapes on the GPU (`gpu_volumes.rs`, ADR 0080): how much a point of the world stands in a volume, as
// `fresnel_volumes` weighs volumes at the reference point (the same distances and fade, checked against its Rust by
// the tests of `gpu_fog.rs` and `gpu_ambient.rs`), and how a field moves towards a volume's value. What volumes carry
// that is blended at each point reads it: the fog (`fog_density.wgsl`), the ambient light (`ambient_light.wgsl`).

// A volume's shape (`VolumeShape::shape`, `GpuShape` in `gpu_volumes.rs`).
const SHAPE_BOX: u32 = 0u;
const SHAPE_CYLINDER: u32 = 1u;
const SHAPE_SPHERE: u32 = 2u;
const SHAPE_EVERYWHERE: u32 = 3u;

// Where a volume stands (`GpuVolumeShape` in `gpu_volumes.rs`).
struct VolumeShape {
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
}

// How far `point` lies outside the shape of `volume`, in meters: 0 inside or on its surface
// (`VolumeShape::distance`).
fn volume_distance(volume: VolumeShape, point: vec3<f32>) -> f32 {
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
fn volume_weight(volume: VolumeShape, point: vec3<f32>) -> f32 {
    if volume.shape == SHAPE_EVERYWHERE {
        return 1.0;
    }
    let distance = volume_distance(volume, point);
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
fn volume_mix(value: f32, towards: f32, weight: f32) -> f32 {
    return towards * weight + value * (1.0 - weight);
}

// A color moved as `volume_mix` moves a value, per channel.
fn volume_mix_color(value: vec3<f32>, towards: vec3<f32>, weight: f32) -> vec3<f32> {
    return towards * weight + value * (1.0 - weight);
}
