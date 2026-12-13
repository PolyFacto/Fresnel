//! What weighing the volumes costs each frame: 100 volumes of every shape, spread over a 100 m square, against one
//! point, as the presentation does (ADR 0080).
//!
//! Run: `cargo bench -p fresnel_volumes --bench weights`.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use fresnel_core::math::Vec3;
use fresnel_ecs::World;
use fresnel_volumes::{Volume, VolumeShape, VolumeWeights};

/// Volumes weighed, many more than a level holds.
const VOLUMES: u32 = 100;
/// Volumes along a side of the grid they stand on.
const GRID_SIDE: u32 = 10;
/// Meters between two neighbouring volumes.
const SPACING_M: f32 = 10.0;
/// Each volume's margin, in meters: wide, so that a few weigh something at once.
const MARGIN_M: f32 = 6.0;

/// The `index`th volume's shape: boxes, cylinders and spheres in turn, with a global volume now and then.
fn shape(index: u32) -> VolumeShape {
    match index % 4 {
        0 => VolumeShape::Box {
            size_m: Vec3::new(6.0, 4.0, 3.0),
            heading: index as f32,
        },
        1 => VolumeShape::Cylinder {
            radius_m: 3.0,
            height_m: 4.0,
        },
        2 => VolumeShape::Sphere { radius_m: 3.0 },
        _ if index % 20 == 3 => VolumeShape::Everywhere,
        _ => VolumeShape::Sphere { radius_m: 2.0 },
    }
}

fn weigh(c: &mut Criterion) {
    let mut world = World::new();
    let volumes: Vec<_> = (0..VOLUMES)
        .map(|index| {
            let at = Vec3::new(
                (index % GRID_SIDE) as f32 * SPACING_M,
                (index / GRID_SIDE) as f32 * SPACING_M,
                0.0,
            );
            let volume = Volume {
                margin_m: MARGIN_M,
                priority: (index % 3) as i32,
                ..Volume::new(shape(index))
            };
            (world.spawn(()), volume, at)
        })
        .collect();
    let mut weights = VolumeWeights::new();
    let point = Vec3::new(42.0, 37.0, 1.0);
    c.bench_function("volumes/weigh_100", |b| {
        b.iter(|| {
            weights.weigh(
                black_box(point),
                volumes
                    .iter()
                    .map(|(entity, volume, at)| (*entity, volume, Some(*at))),
            );
            black_box(weights.as_slice().len())
        });
    });
}

criterion_group!(benches, weigh);
criterion_main!(benches);
