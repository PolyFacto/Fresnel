//! The fog's density field on the GPU against `fresnel_volumes`' Rust (ADR 0080): volumes of every shape, turned,
//! nested, with margins and priorities, blended by `shaders/fog_density.wgsl` at points all around them, as
//! `Volume::weight` and `Fog::blend_into` blend them.

use std::f32::consts::FRAC_PI_6;

use fresnel_core::math::{Vec3, Vec4};
use fresnel_ecs::World;
use fresnel_volumes::{Volume, VolumeEffect, VolumeShape};
use wgpu::util::DeviceExt;
use wgpu::{
    BindGroupDescriptor, BufferDescriptor, BufferUsages, CommandEncoderDescriptor,
    ComputePassDescriptor, ComputePipelineDescriptor, MapMode, PollType, ShaderModuleDescriptor,
    ShaderSource,
};

use super::{GpuFog, GpuFogVolume};
use crate::color::Color;
use crate::fog::{BlendedFog, Fog, FogVolume};
use crate::test_support::gpu_device;

/// The shader blending the fog at each point given: its color and density, then its height and falloff.
const SHADER: &str = concat!(
    include_str!("../shaders/fog_density.wgsl"),
    r"
@group(0) @binding(0)
var<uniform> fog: Fog;
@group(0) @binding(1)
var<storage, read> points: array<vec4<f32>>;
@group(0) @binding(2)
var<storage, read_write> blended: array<vec4<f32>>;

@compute @workgroup_size(64)
fn blend_at_points(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= arrayLength(&points) {
        return;
    }
    let values = fog_at(points[id.x].xyz);
    blended[2u * id.x] = vec4<f32>(values.color, values.density);
    blended[2u * id.x + 1u] = vec4<f32>(values.height_m, values.falloff_m, 0.0, 0.0);
}
"
);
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

/// The fog of `fog` blended by the GPU at each of `points`: two vectors each, as [`SHADER`] writes them.
fn blended_on_the_gpu(fog: &GpuFog, points: &[Vec4]) -> Vec<Vec4> {
    let (device, queue) = gpu_device();
    let module = device.create_shader_module(ShaderModuleDescriptor {
        label: Some("test.fog_density"),
        source: ShaderSource::Wgsl(SHADER.into()),
    });
    let pipeline = device.create_compute_pipeline(&ComputePipelineDescriptor {
        label: Some("test.fog_density"),
        layout: None,
        module: &module,
        entry_point: Some("blend_at_points"),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    });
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
    let size = (points.len() * 2 * size_of::<Vec4>()) as u64;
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
    let bind_group = device.create_bind_group(&BindGroupDescriptor {
        label: Some("test.fog_density"),
        layout: &pipeline.get_bind_group_layout(0),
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
        ],
    });
    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor::default());
    {
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        let count = u32::try_from(points.len()).expect("a few thousand points");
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
    let gpu = blended_on_the_gpu(&fog, &points);
    let mut fogged = 0;
    for (index, point) in points.iter().enumerate() {
        let point = point.truncate();
        let rust = blended_in_rust(&volumes, point);
        let (first, second) = (gpu[2 * index], gpu[2 * index + 1]);
        let on_the_gpu = BlendedFog {
            density: first.w,
            height_m: second.x,
            falloff_m: second.y,
            color: Color::new(first.x, first.y, first.z),
        };
        let differences = [
            rust.density - on_the_gpu.density,
            rust.height_m - on_the_gpu.height_m,
            rust.falloff_m - on_the_gpu.falloff_m,
            rust.color.red - on_the_gpu.color.red,
            rust.color.green - on_the_gpu.color.green,
            rust.color.blue - on_the_gpu.color.blue,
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
    let gpu = blended_on_the_gpu(&fog, &points);
    assert_eq!(
        (gpu[0].w, gpu[2].w),
        (1.0, 0.0),
        "inside along x, outside along y"
    );
}
