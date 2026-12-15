//! The ambient light by place on the GPU against the engine's Rust (ADR 0084): the scene's light and volumes of
//! every shape, turned, nested, with margins and priorities, blended by `shaders/ambient_light.wgsl` at points all
//! around them, as `Volume::weight` and `AmbientLight::blend_into` blend them.

use std::f32::consts::FRAC_PI_6;

use fresnel_core::math::Vec3;
use fresnel_ecs::World;
use fresnel_volumes::{Volume, VolumeShape};

use super::GpuAmbient;
use crate::ambient_light::{AmbientLight, AmbientVolumes};
use crate::color::Color;
use crate::placed_volume::PlacedVolume;
use crate::test_support::{PointsShader, gpu_device, points_around_the_origin};

/// The shader blending the ambient light at each point given, into [`VECTORS_PER_POINT`] vectors a point: the sky's
/// illuminance, then the ground's.
const SHADER: &str = concat!(
    // What `ambient_light.wgsl` reads of `light_reach.wgsl`, which reads the frame's lights.
    "const PI: f32 = 3.14159265358979;\n",
    include_str!("../shaders/volume_shape.wgsl"),
    include_str!("../shaders/ambient_light.wgsl"),
    r"
@group(0) @binding(0)
var<uniform> ambient: Ambient;
@group(0) @binding(1)
var<storage, read> points: array<vec4<f32>>;
@group(0) @binding(2)
var<storage, read_write> blended: array<vec4<f32>>;

@compute @workgroup_size(64)
fn blend_at_points(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= arrayLength(&points) {
        return;
    }
    let around = ambient_at(points[id.x].xyz);
    blended[2u * id.x] = vec4<f32>(around.sky_illuminance, 0.0);
    blended[2u * id.x + 1u] = vec4<f32>(around.ground_illuminance, 0.0);
}
"
);
/// Vectors the shader writes a point.
const VECTORS_PER_POINT: usize = 2;
/// Largest difference accepted between the GPU's illuminances and the Rust's, as a share of the brightest light
/// compared: rounding.
const TOLERANCE: f32 = 1e-5;
/// The scene's illuminance, and the darkest place's: a courtyard at dusk, a crypt.
const SCENE_LUX: f32 = 20.0;
const CRYPT_LUX: f32 = 0.5;

/// The lights compared: the scene's, then a turned box (a crypt, darker), a cylinder (a well, its own sky) and a
/// sphere nested in the box (a brazier's glow on the ground), each naming some fields.
fn volumes(world: &mut World) -> AmbientVolumes {
    let mut volume = |shape, margin_m, priority, carried, position| PlacedVolume {
        entity: world.spawn(()),
        volume: Volume {
            shape,
            margin_m,
            priority,
        },
        carried,
        position,
    };
    let lights = [
        volume(
            VolumeShape::Everywhere,
            0.0,
            0,
            AmbientLight::new(
                Color::new(0.6, 0.7, 1.0),
                Color::new(0.35, 0.3, 0.25),
                SCENE_LUX,
            ),
            None,
        ),
        volume(
            VolumeShape::Box {
                size_m: Vec3::new(6.0, 4.0, 3.0),
                heading: FRAC_PI_6,
            },
            1.5,
            1,
            AmbientLight {
                illuminance_lux: Some(CRYPT_LUX),
                ground: Some(Color::new(0.1, 0.1, 0.12)),
                ..AmbientLight::default()
            },
            Some(Vec3::new(1.0, -0.5, 1.0)),
        ),
        volume(
            VolumeShape::Cylinder {
                radius_m: 1.5,
                height_m: 4.0,
            },
            1.0,
            2,
            AmbientLight {
                sky: Some(Color::new(0.2, 0.9, 0.4)),
                ..AmbientLight::default()
            },
            Some(Vec3::new(-3.0, 2.5, -0.5)),
        ),
        volume(
            VolumeShape::Sphere { radius_m: 1.0 },
            0.75,
            3,
            AmbientLight {
                ground: Some(Color::new(1.0, 0.4, 0.2)),
                illuminance_lux: Some(5.0),
                ..AmbientLight::default()
            },
            Some(Vec3::new(2.0, 0.0, 0.5)),
        ),
    ];
    let [scene, places @ ..] = lights;
    let mut volumes = AmbientVolumes::default();
    volumes.gather_over(Some(scene), places);
    volumes
}

#[test]
fn the_gpu_blends_the_ambient_light_as_the_rust_does() {
    let mut world = World::new();
    let volumes = volumes(&mut world);
    let mut ambient = GpuAmbient::default();
    ambient.gather(volumes.as_slice(), |_| true);
    let points = points_around_the_origin();
    let (device, queue) = gpu_device();
    let shader = PointsShader {
        source: SHADER,
        entry: "blend_at_points",
        uniform: bytemuck::bytes_of(&ambient),
        vectors_per_point: VECTORS_PER_POINT,
        reads: Vec::new(),
    };
    let gpu = shader.run(&device, &queue, &points);
    let mut in_the_crypt = 0;
    let mut in_the_well = 0;
    for (index, point) in points.iter().enumerate() {
        let point = point.truncate();
        let rust = volumes.blended_at(point);
        let [sky, ground] = [0, 1].map(|vector| gpu[VECTORS_PER_POINT * index + vector].truncate());
        let expected = [
            rust.sky.to_vec3() * rust.illuminance_lux,
            rust.ground.to_vec3() * rust.illuminance_lux,
        ];
        assert!(
            sky.abs_diff_eq(expected[0], TOLERANCE * SCENE_LUX)
                && ground.abs_diff_eq(expected[1], TOLERANCE * SCENE_LUX),
            "at {point}: the GPU blends {sky} and {ground}, the Rust {rust:?}"
        );
        if rust.illuminance_lux == CRYPT_LUX {
            in_the_crypt += 1;
        }
        if rust.sky.green > 0.85 {
            in_the_well += 1;
        }
    }
    // The points reach into the shaped volumes, not only the scene's light.
    assert!(in_the_crypt > points.len() / 20, "{in_the_crypt} points");
    assert!(in_the_well > 0);
}

#[test]
fn without_volumes_the_gpu_lights_by_the_neutral_light() {
    let ambient = GpuAmbient::default();
    let (device, queue) = gpu_device();
    let shader = PointsShader {
        source: SHADER,
        entry: "blend_at_points",
        uniform: bytemuck::bytes_of(&ambient),
        vectors_per_point: VECTORS_PER_POINT,
        reads: Vec::new(),
    };
    let gpu = shader.run(&device, &queue, &[Vec3::ONE.extend(0.0)]);
    let neutral = Vec3::splat(ambient.base_illuminance_lux);
    assert_eq!([gpu[0].truncate(), gpu[1].truncate()], [neutral, neutral]);
}
