//! The fog's density field on the GPU against `fresnel_volumes`' Rust (ADR 0080): volumes of every shape, turned,
//! nested, with margins and priorities, blended by `shaders/fog_density.wgsl` at points all around them, as
//! `Volume::weight` and `Fog::blend_into` blend them. Then its noise (ADR 0082): its range, its contrast and its
//! swirls' size at any size, smooth across sizes, and what it moves of the fog.

use std::f32::consts::FRAC_PI_6;

use fresnel_core::math::{Vec3, Vec4};
use fresnel_ecs::World;
use fresnel_volumes::{Volume, VolumeEffect, VolumeShape};
use wgpu::util::DeviceExt;
use wgpu::{
    BindGroupDescriptor, BindGroupLayout, BindGroupLayoutDescriptor, BufferBindingType,
    BufferDescriptor, BufferUsages, CommandEncoderDescriptor, ComputePassDescriptor,
    ComputePipeline, ComputePipelineDescriptor, Device, MapMode, PipelineLayoutDescriptor,
    PollType, ShaderModuleDescriptor, ShaderSource, ShaderStages,
};

use super::{GpuFog, GpuFogBuffer, GpuFogVolume};
use crate::color::Color;
use crate::fog::{BlendedFog, Fog, FogVolume};
use crate::fog_noise::FogNoise;
use crate::gpu_lights::buffer_entry;
use crate::test_support::gpu_device;

/// The shader blending the fog at each point given (`blend_at_points`), or reading its noise there
/// (`noise_at_points`), into [`VECTORS_PER_POINT`] vectors a point.
const SHADER: &str = concat!(
    include_str!("../shaders/fog_density.wgsl"),
    r"
@group(0) @binding(0)
var<uniform> fog: Fog;
@group(0) @binding(1)
var<storage, read> points: array<vec4<f32>>;
@group(0) @binding(2)
var<storage, read_write> blended: array<vec4<f32>>;
@group(0) @binding(3)
var fog_noise: texture_3d<f32>;
@group(0) @binding(4)
var fog_noise_sampler: sampler;

@compute @workgroup_size(64)
fn blend_at_points(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= arrayLength(&points) {
        return;
    }
    let values = fog_blend_at(points[id.x].xyz);
    blended[3u * id.x] = vec4<f32>(values.color, values.density);
    blended[3u * id.x + 1u] = vec4<f32>(values.height_m, values.falloff_m, values.height_variation_m, values.density_variation);
    blended[3u * id.x + 2u] = vec4<f32>(values.swirl_size_m, 0.0, 0.0, 0.0);
}

// The noises at each point, in swirls of the size its `w` gives; then the fog there, its noise applied.
@compute @workgroup_size(64)
fn noise_at_points(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= arrayLength(&points) {
        return;
    }
    let point = points[id.x];
    let values = fog_at(point.xyz);
    blended[3u * id.x] = vec4<f32>(
        fog_height_noise(point.xyz, point.w),
        fog_density_noise(point.xyz, point.w),
        values.density,
        values.height_m,
    );
    blended[3u * id.x + 1u] = vec4<f32>(0.0);
    blended[3u * id.x + 2u] = vec4<f32>(0.0);
}
"
);
/// Vectors the shader writes a point.
const VECTORS_PER_POINT: usize = 3;
/// Where the shader binds the fog's noise, then its sampler.
const NOISE_BINDING: u32 = 3;
/// Invocations of a workgroup of the shader.
const WORKGROUP_SIZE: u32 = 64;
/// Largest difference accepted between the GPU's values and the Rust's: rounding.
const TOLERANCE: f32 = 1e-4;

/// The volumes compared: a global haze, a turned box (a crypt), a cylinder (a well) and a sphere nested in the box,
/// each naming some fields, in the order they apply.
fn volumes(world: &mut World) -> Vec<FogVolume> {
    let mut volume = |shape, margin_m, priority, fog, position| FogVolume {
        entity: world.spawn(()),
        volume: Volume {
            shape,
            margin_m,
            priority,
        },
        fog,
        position,
    };
    vec![
        volume(
            VolumeShape::Everywhere,
            0.0,
            0,
            Fog {
                density: Some(0.02),
                falloff_m: Some(3.0),
                ..Fog::default()
            },
            None,
        ),
        volume(
            VolumeShape::Box {
                size_m: Vec3::new(6.0, 4.0, 3.0),
                heading: FRAC_PI_6,
            },
            1.5,
            1,
            Fog {
                density: Some(0.4),
                height_m: Some(0.3),
                falloff_m: Some(0.8),
                color: Some(Color::new(0.6, 0.7, 0.9)),
                height_variation_m: Some(0.2),
                density_variation: Some(0.5),
                swirl_size_m: Some(1.5),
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
            Fog {
                density: Some(1.2),
                height_m: Some(-1.0),
                swirl_size_m: Some(6.0),
                ..Fog::default()
            },
            Some(Vec3::new(-3.0, 2.5, -0.5)),
        ),
        volume(
            VolumeShape::Sphere { radius_m: 1.0 },
            0.75,
            3,
            Fog {
                color: Some(Color::new(1.0, 0.4, 0.2)),
                falloff_m: Some(0.2),
                ..Fog::default()
            },
            Some(Vec3::new(2.0, 0.0, 0.5)),
        ),
    ]
}

/// Points all around the volumes, inside, across their margins and beyond: a grid off their centers.
fn points() -> Vec<Vec4> {
    const STEPS: [i32; 2] = [-9, 9];
    const SPACING_M: f32 = 0.43;
    let mut points = Vec::new();
    for x in STEPS[0]..=STEPS[1] {
        for y in STEPS[0]..=STEPS[1] {
            for z in -4..=6 {
                let at = Vec3::new(x as f32, y as f32, z as f32) * SPACING_M + 0.01;
                points.push(at.extend(0.0));
            }
        }
    }
    points
}

/// The fog at `point`, as the Rust blends it: each volume weighing something there, in the order they apply.
fn blended_in_rust(volumes: &[FogVolume], point: Vec3) -> BlendedFog {
    let mut blended = BlendedFog::default();
    for fog in volumes {
        let weight = fog.volume.weight(fog.position, point);
        if weight > 0.0 {
            fog.fog.blend_into(&mut blended, weight);
        }
    }
    blended
}

/// The pipeline running the entry point `entry` of [`SHADER`], and the layout of its group, laid out in full: an
/// entry point not reading the noise still binds it.
fn create_pipeline(device: &Device, entry: &str) -> (ComputePipeline, BindGroupLayout) {
    let module = device.create_shader_module(ShaderModuleDescriptor {
        label: Some("test.fog_density"),
        source: ShaderSource::Wgsl(SHADER.into()),
    });
    let storage = |binding, read_only| {
        buffer_entry(
            binding,
            ShaderStages::COMPUTE,
            BufferBindingType::Storage { read_only },
            0,
        )
    };
    let [noise_texture, noise_sampler] =
        FogNoise::layout_entries(NOISE_BINDING, ShaderStages::COMPUTE);
    let group_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("test.fog_density"),
        entries: &[
            GpuFogBuffer::layout_entry(0, ShaderStages::COMPUTE),
            storage(1, true),
            storage(2, false),
            noise_texture,
            noise_sampler,
        ],
    });
    let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("test.fog_density"),
        bind_group_layouts: &[Some(&group_layout)],
        immediate_size: 0,
    });
    let pipeline = device.create_compute_pipeline(&ComputePipelineDescriptor {
        label: Some("test.fog_density"),
        layout: Some(&layout),
        module: &module,
        entry_point: Some(entry),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    });
    (pipeline, group_layout)
}

/// What the entry point `entry` of [`SHADER`] writes for the fog of `fog` at each of `points`: [`VECTORS_PER_POINT`]
/// vectors each.
fn run_on_the_gpu(fog: &GpuFog, points: &[Vec4], entry: &str) -> Vec<Vec4> {
    let (device, queue) = gpu_device();
    let (pipeline, group_layout) = create_pipeline(&device, entry);
    let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("test.fog"),
        contents: bytemuck::bytes_of(fog),
        usage: BufferUsages::UNIFORM,
    });
    let input = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("test.points"),
        contents: bytemuck::cast_slice(points),
        usage: BufferUsages::STORAGE,
    });
    let size = (points.len() * VECTORS_PER_POINT * size_of::<Vec4>()) as u64;
    let output = device.create_buffer(&BufferDescriptor {
        label: Some("test.blended"),
        size,
        usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback = device.create_buffer(&BufferDescriptor {
        label: Some("test.readback"),
        size,
        usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let noise = FogNoise::new(&device, &queue);
    let [noise_texture, noise_sampler] = noise.entries(NOISE_BINDING);
    let bind_group = device.create_bind_group(&BindGroupDescriptor {
        label: Some("test.fog_density"),
        layout: &group_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: input.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: output.as_entire_binding(),
            },
            noise_texture,
            noise_sampler,
        ],
    });
    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor::default());
    {
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        let count = u32::try_from(points.len()).expect("some thousands of points");
        pass.dispatch_workgroups(count.div_ceil(WORKGROUP_SIZE), 1, 1);
    }
    encoder.copy_buffer_to_buffer(&output, 0, &readback, 0, size);
    queue.submit([encoder.finish()]);
    readback.slice(..).map_async(MapMode::Read, |result| {
        result.expect("the readback buffer maps");
    });
    device
        .poll(PollType::wait_indefinitely())
        .expect("the GPU finishes");
    let mapped = readback
        .slice(..)
        .get_mapped_range()
        .expect("the readback buffer is mapped");
    bytemuck::cast_slice(&mapped).to_vec()
}

#[test]
fn the_gpu_blends_the_fog_as_the_rust_does() {
    let mut world = World::new();
    let volumes = volumes(&mut world);
    let mut fog = GpuFog::default();
    fog.gather(&volumes, |_| true);
    let points = points();
    let gpu = run_on_the_gpu(&fog, &points, "blend_at_points");
    let mut fogged = 0;
    for (index, point) in points.iter().enumerate() {
        let point = point.truncate();
        let rust = blended_in_rust(&volumes, point);
        let [first, second, third] =
            [0, 1, 2].map(|vector| gpu[VECTORS_PER_POINT * index + vector]);
        let on_the_gpu = BlendedFog {
            density: first.w,
            height_m: second.x,
            falloff_m: second.y,
            color: Color::new(first.x, first.y, first.z),
            height_variation_m: second.z,
            density_variation: second.w,
            swirl_size_m: third.x,
        };
        let differences = [
            rust.density - on_the_gpu.density,
            rust.height_m - on_the_gpu.height_m,
            rust.falloff_m - on_the_gpu.falloff_m,
            rust.color.red - on_the_gpu.color.red,
            rust.color.green - on_the_gpu.color.green,
            rust.color.blue - on_the_gpu.color.blue,
            rust.height_variation_m - on_the_gpu.height_variation_m,
            rust.density_variation - on_the_gpu.density_variation,
            rust.swirl_size_m - on_the_gpu.swirl_size_m,
        ];
        assert!(
            differences
                .iter()
                .all(|difference| difference.abs() < TOLERANCE),
            "at {point}: the GPU blends {on_the_gpu:?}, the Rust {rust:?}"
        );
        if rust.density > BlendedFog::DEFAULT.density + 0.1 {
            fogged += 1;
        }
    }
    // The points reach into the shaped volumes, not only the haze.
    assert!(fogged > points.len() / 20, "{fogged} points in the mist");
    // Every shape's own fields show somewhere: the sphere's color, the well's height.
    assert!(points.iter().any(|point| {
        let rust = blended_in_rust(&volumes, point.truncate());
        rust.color.red > 0.9 && rust.color.blue < 0.5
    }));
}

#[test]
fn a_turned_box_is_turned_as_in_rust() {
    // A long box turned a quarter: its own y axis along the world's x.
    let mut world = World::new();
    let volume = FogVolume {
        entity: world.spawn(()),
        volume: Volume::new(VolumeShape::Box {
            size_m: Vec3::new(1.0, 6.0, 1.0),
            heading: std::f32::consts::FRAC_PI_2,
        }),
        fog: Fog {
            density: Some(1.0),
            ..Fog::default()
        },
        position: Some(Vec3::ZERO),
    };
    let gpu = GpuFogVolume::new(&volume);
    // Its right along the world's −y, its front along x.
    assert!(
        gpu.axes.abs_diff_eq(Vec4::new(0.0, -1.0, 1.0, 0.0), 1e-6),
        "{}",
        gpu.axes
    );
    let mut fog = GpuFog::default();
    fog.gather(&[volume], |_| true);
    let points = [Vec4::new(2.5, 0.0, 0.0, 0.0), Vec4::new(0.0, 2.5, 0.0, 0.0)];
    let gpu = run_on_the_gpu(&fog, &points, "blend_at_points");
    assert_eq!(
        (gpu[0].w, gpu[VECTORS_PER_POINT].w),
        (1.0, 0.0),
        "inside along x, outside along y"
    );
}

/// A fog everywhere, its density varying by `density_variation` and its height by `height_variation_m`, in swirls of
/// 2 m.
fn varying_fog(density_variation: f32, height_variation_m: f32) -> GpuFog {
    let mut world = World::new();
    let volume = FogVolume {
        entity: world.spawn(()),
        volume: Volume::new(VolumeShape::Everywhere),
        fog: Fog {
            density: Some(DENSITY),
            height_m: Some(HEIGHT_M),
            density_variation: Some(density_variation),
            height_variation_m: Some(height_variation_m),
            ..Fog::default()
        },
        position: None,
    };
    let mut fog = GpuFog::default();
    fog.gather(&[volume], |_| true);
    fog
}

/// The density and the height of [`varying_fog`].
const DENSITY: f32 = 0.5;
const HEIGHT_M: f32 = 0.3;

/// Points over a stretch of `swirls` swirls of `swirl_size_m` across, `SAMPLES` along each side, on a plane leaning
/// through the three axes (so as to sample the noise in 3D), each with its swirls' size in `w`.
fn noise_points(swirl_size_m: f32, swirls: f32) -> Vec<Vec4> {
    const SAMPLES: u16 = 64;
    let step_m = swirl_size_m * swirls / f32::from(SAMPLES);
    let mut points = Vec::new();
    for across in 0..SAMPLES {
        for along in 0..SAMPLES {
            let (across, along) = (f32::from(across) * step_m, f32::from(along) * step_m);
            let at = Vec3::new(across + 0.37 * along, along, 0.61 * across - 0.29 * along) + 0.123;
            points.push(at.extend(swirl_size_m));
        }
    }
    points
}

/// The mean and the standard deviation of `values`.
fn mean_and_deviation(values: &[f32]) -> (f32, f32) {
    let count = values.len() as f32;
    let mean = values.iter().sum::<f32>() / count;
    let variance = values
        .iter()
        .map(|value| (value - mean).powi(2))
        .sum::<f32>()
        / count;
    (mean, variance.sqrt())
}

/// The noise of the density, then of the height, at each of `points`.
fn noises(points: &[Vec4]) -> [Vec<f32>; 2] {
    let gpu = run_on_the_gpu(&varying_fog(0.0, 0.0), points, "noise_at_points");
    let at = |index: usize| gpu[VECTORS_PER_POINT * index];
    [
        (0..points.len()).map(|index| at(index).y).collect(),
        (0..points.len()).map(|index| at(index).x).collect(),
    ]
}

#[test]
fn the_noise_varies_as_much_at_any_size_of_swirls() {
    // Whole powers of two and sizes between, over the same number of swirls.
    let mut deviations = Vec::new();
    for swirl_size_m in [1.0, 1.3, 1.5, 1.7, 2.0, 4.0] {
        for values in noises(&noise_points(swirl_size_m, 12.0)) {
            let (mean, deviation) = mean_and_deviation(&values);
            assert!(mean.abs() < 0.1, "a mean of {mean} at {swirl_size_m} m");
            assert!(
                values.iter().all(|value| (-1.0..=1.0).contains(value)),
                "within −1 and 1"
            );
            let clipped = values.iter().filter(|value| value.abs() >= 1.0).count();
            assert!(
                clipped * 25 < values.len(),
                "{clipped} of {} points clipped at {swirl_size_m} m",
                values.len()
            );
            deviations.push(deviation);
        }
    }
    let least = deviations.iter().copied().fold(f32::INFINITY, f32::min);
    let most = deviations.iter().copied().fold(0.0, f32::max);
    assert!(least > 0.3, "the noise varies: {deviations:?}");
    assert!(most < least * 1.25, "as much at any size: {deviations:?}");
}

/// How much the noises change between points a hundredth of `swirl_size_m` apart, on average: about as much at every
/// size if the swirls grow with it, unstretched.
fn roughness(swirl_size_m: f32) -> f32 {
    let step_m = swirl_size_m / 100.0;
    let points: Vec<_> = noise_points(swirl_size_m, 12.0)
        .into_iter()
        .flat_map(|point| [point, point + Vec4::new(step_m, 0.0, 0.0, 0.0)])
        .collect();
    let [density, height] = noises(&points);
    let changes: f32 = [density, height]
        .iter()
        .flat_map(|values| values.chunks(2).map(|pair| (pair[1] - pair[0]).abs()))
        .sum();
    changes / points.len() as f32
}

#[test]
fn the_swirls_grow_with_their_size_unstretched() {
    let sizes = [1.0, 1.25, 1.5, 1.75, 2.0, 3.0, 4.0];
    let roughness: Vec<_> = sizes.iter().map(|&size| roughness(size)).collect();
    let least = roughness.iter().copied().fold(f32::INFINITY, f32::min);
    let most = roughness.iter().copied().fold(0.0, f32::max);
    assert!(most < least * 1.1, "{roughness:?} at {sizes:?} m");
}

/// The most the noises change at the same points, in swirls of `smaller`, then of `larger`.
fn most_change(smaller: f32, larger: f32) -> f32 {
    let points = noise_points(smaller, 4.0);
    let resized: Vec<_> = points
        .iter()
        .map(|point| point.truncate().extend(larger))
        .collect();
    let [before, after] = [noises(&points), noises(&resized)];
    before
        .iter()
        .flatten()
        .zip(after.iter().flatten())
        .map(|(before, after)| (before - after).abs())
        .fold(0.0, f32::max)
}

#[test]
fn the_noise_changes_smoothly_with_the_size_of_the_swirls() {
    // Across a whole power of two, where its octaves change: the less the size changes, the less the noise does, as
    // it would not across a jump.
    let wide = most_change(1.99, 2.01);
    let narrow = most_change(1.999, 2.001);
    assert!(
        narrow < wide / 5.0,
        "{narrow} across 2 ± 0.001 m, {wide} across 2 ± 0.01 m"
    );
}

#[test]
fn the_noise_moves_the_density_and_the_height_within_their_variations() {
    let points = noise_points(2.0, 12.0);
    let even = run_on_the_gpu(&varying_fog(0.0, 0.0), &points, "noise_at_points");
    let varying = run_on_the_gpu(&varying_fog(1.0, 0.25), &points, "noise_at_points");
    let mut density = Vec::new();
    let mut height = Vec::new();
    for index in 0..points.len() {
        let (even, varying) = (
            even[VECTORS_PER_POINT * index],
            varying[VECTORS_PER_POINT * index],
        );
        assert_eq!((even.z, even.w), (DENSITY, HEIGHT_M), "an even fog");
        assert!((0.0..=2.0 * DENSITY).contains(&varying.z), "{}", varying.z);
        assert!(
            (varying.w - HEIGHT_M).abs() <= 0.25 + TOLERANCE,
            "{}",
            varying.w
        );
        // The density by its noise, the height by its own.
        assert!((varying.z - DENSITY * (1.0 + varying.y).max(0.0)).abs() < TOLERANCE);
        assert!((varying.w - (HEIGHT_M + 0.25 * varying.x)).abs() < TOLERANCE);
        density.push(varying.z);
        height.push(varying.w);
    }
    let (_, density_deviation) = mean_and_deviation(&density);
    let (_, height_deviation) = mean_and_deviation(&height);
    assert!(density_deviation > 0.1 && height_deviation > 0.05);
}

#[test]
fn the_height_s_noise_lies_over_the_ground_apart_from_the_density_s() {
    let low = noise_points(2.0, 12.0);
    let high: Vec<_> = low.iter().map(|point| *point + Vec4::Z * 3.0).collect();
    let [low_density, low_height] = noises(&low);
    let [high_density, high_height] = noises(&high);
    assert_eq!(low_height, high_height, "the same at any height");
    assert_ne!(low_density, high_density, "the density's in 3D");
    // Not following each other.
    let (_, density_deviation) = mean_and_deviation(&low_density);
    let (_, height_deviation) = mean_and_deviation(&low_height);
    let covariance = low_density
        .iter()
        .zip(&low_height)
        .map(|(density, height)| density * height)
        .sum::<f32>()
        / low.len() as f32;
    let correlation = covariance / (density_deviation * height_deviation);
    assert!(correlation.abs() < 0.2, "a correlation of {correlation}");
}
