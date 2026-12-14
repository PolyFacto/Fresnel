//! The frame's fog on the GPU (ADR 0080): the volumes carrying [`Fog`](crate::Fog) the camera may show, their
//! shapes, margins and fog values, in a uniform buffer the lighting and the volumetric fog read
//! (`shaders/fog_density.wgsl`), blending them at each fogged point; and the noise breaking it up (ADR 0082,
//! [`FogNoise`]).

use std::mem::size_of;
use std::time::Duration;

use bytemuck::{Pod, Zeroable};
use fresnel_core::log::Level;
use fresnel_core::math::{Vec3, Vec4};
use fresnel_core::{log_every, profile_set};
use fresnel_volumes::{VolumeShape, heading_axes};
use wgpu::{
    BindGroupEntry, BindGroupLayoutEntry, Buffer, BufferAddress, BufferBindingType,
    BufferDescriptor, BufferUsages, Device, Queue, ShaderStages,
};

use crate::camera::CameraView;
use crate::fog::{BlendedFog, FogVolume, FogVolumes};
use crate::fog_noise::FogNoise;
use crate::gpu_lights::buffer_entry;

/// The most volumes carrying fog a frame draws (`MAX_FOG_VOLUMES` in `shaders/fog_density.wgsl`): a level holds a
/// few. Beyond, those of the lowest priorities are left out, those the others cover.
pub(crate) const MAX_FOG_VOLUMES: usize = 32;

/// Interval between two warnings about too many fog volumes in view, which may repeat every frame.
const REPORT_INTERVAL: Duration = Duration::from_secs(5);

/// Half of a whole: a box's half size, a cylinder's half height.
const HALF: f32 = 0.5;

/// A volume's shape as the shader reads it (`SHAPE_*` in `shaders/fog_density.wgsl`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
enum GpuShape {
    Box = 0,
    Cylinder = 1,
    Sphere = 2,
    Everywhere = 3,
}

/// The fields a volume names (`NAMES_*` in `shaders/fog_density.wgsl`).
const NAMES_DENSITY: u32 = 1;
const NAMES_HEIGHT: u32 = 2;
const NAMES_FALLOFF: u32 = 4;
const NAMES_COLOR: u32 = 8;
const NAMES_HEIGHT_VARIATION: u32 = 16;
const NAMES_DENSITY_VARIATION: u32 = 32;
const NAMES_SWIRL_SIZE: u32 = 64;

/// A volume carrying fog as the shader reads it (`FogVolume` in `shaders/fog_density.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
struct GpuFogVolume {
    /// Where it stands, in meters.
    position: Vec3,
    /// A [`GpuShape`].
    shape: u32,
    /// A box's half size along its own axes; a cylinder's radius (`x`) and half height (`z`); a sphere's radius
    /// (`x`).
    extent: Vec3,
    margin_m: f32,
    /// A box's own x axis (`xy`) and y axis (`zw`) on the ground.
    axes: Vec4,
    /// The fields it names, as [`named`](Self::named) says; zero for the others.
    color: Vec3,
    density: f32,
    height_m: f32,
    falloff_m: f32,
    /// `NAMES_*`.
    named: u32,
    height_variation_m: f32,
    density_variation: f32,
    swirl_size_m: f32,
    unused: [u32; 2],
}

impl GpuFogVolume {
    /// `fog` as the shader reads it; at the origin without a position (a global volume's, which needs none).
    fn new(fog: &FogVolume) -> Self {
        let (shape, extent, axes) = match fog.volume.shape {
            VolumeShape::Box { size_m, heading } => {
                let [right, forward] = heading_axes(heading);
                let axes = Vec4::new(right.x, right.y, forward.x, forward.y);
                (GpuShape::Box, size_m * HALF, axes)
            }
            VolumeShape::Cylinder { radius_m, height_m } => (
                GpuShape::Cylinder,
                Vec3::new(radius_m, radius_m, height_m * HALF),
                Vec4::ZERO,
            ),
            VolumeShape::Sphere { radius_m } => {
                (GpuShape::Sphere, Vec3::splat(radius_m), Vec4::ZERO)
            }
            VolumeShape::Everywhere => (GpuShape::Everywhere, Vec3::ZERO, Vec4::ZERO),
        };
        let named = [
            (fog.fog.density.is_some(), NAMES_DENSITY),
            (fog.fog.height_m.is_some(), NAMES_HEIGHT),
            (fog.fog.falloff_m.is_some(), NAMES_FALLOFF),
            (fog.fog.color.is_some(), NAMES_COLOR),
            (fog.fog.height_variation_m.is_some(), NAMES_HEIGHT_VARIATION),
            (fog.fog.density_variation.is_some(), NAMES_DENSITY_VARIATION),
            (fog.fog.swirl_size_m.is_some(), NAMES_SWIRL_SIZE),
        ]
        .into_iter()
        .filter(|(is_named, _)| *is_named)
        .fold(0, |named, (_, flag)| named | flag);
        Self {
            position: fog.position.unwrap_or(Vec3::ZERO),
            shape: shape as u32,
            extent,
            margin_m: fog.volume.margin_m,
            axes,
            color: fog.fog.color.map_or(Vec3::ZERO, |color| color.to_vec3()),
            density: fog.fog.density.unwrap_or_default(),
            height_m: fog.fog.height_m.unwrap_or_default(),
            falloff_m: fog.fog.falloff_m.unwrap_or_default(),
            named,
            height_variation_m: fog.fog.height_variation_m.unwrap_or_default(),
            density_variation: fog.fog.density_variation.unwrap_or_default(),
            swirl_size_m: fog.fog.swirl_size_m.unwrap_or_default(),
            unused: [0; 2],
        }
    }
}

/// The frame's fog as the shader reads it (`Fog` in `shaders/fog_density.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
struct GpuFog {
    /// The engine's defaults ([`BlendedFog::DEFAULT`]).
    base_color: Vec3,
    base_density: f32,
    base_height_m: f32,
    base_falloff_m: f32,
    /// Volumes in [`volumes`](Self::volumes).
    count: u32,
    base_height_variation_m: f32,
    base_density_variation: f32,
    base_swirl_size_m: f32,
    unused: [u32; 2],
    /// The volumes in view, in the order they apply.
    volumes: [GpuFogVolume; MAX_FOG_VOLUMES],
}

impl Default for GpuFog {
    /// No volume, the engine's defaults.
    fn default() -> Self {
        let BlendedFog {
            density,
            height_m,
            falloff_m,
            color,
            height_variation_m,
            density_variation,
            swirl_size_m,
        } = BlendedFog::DEFAULT;
        Self {
            base_color: color.to_vec3(),
            base_density: density,
            base_height_m: height_m,
            base_falloff_m: falloff_m,
            count: 0,
            base_height_variation_m: height_variation_m,
            base_density_variation: density_variation,
            base_swirl_size_m: swirl_size_m,
            unused: [0; 2],
            volumes: [GpuFogVolume::default(); MAX_FOG_VOLUMES],
        }
    }
}

impl GpuFog {
    /// The fog of `volumes`, in the order they apply, the camera may show (`may_show`): the last
    /// [`MAX_FOG_VOLUMES`], of the highest priorities. Returns how many it may show.
    fn gather(&mut self, volumes: &[FogVolume], may_show: impl Fn(&FogVolume) -> bool) -> usize {
        let shown = volumes.iter().filter(|fog| may_show(fog));
        let count = shown.clone().count();
        let kept = shown.skip(count.saturating_sub(MAX_FOG_VOLUMES));
        let mut stored = 0;
        for (slot, fog) in self.volumes.iter_mut().zip(kept) {
            *slot = GpuFogVolume::new(fog);
            stored += 1;
        }
        self.count = u32::try_from(stored).expect("at most `MAX_FOG_VOLUMES`");
        count
    }
}

/// Bytes of the fog in its buffer.
const FOG_SIZE: BufferAddress = size_of::<GpuFog>() as BufferAddress;

/// The frame's fog on the GPU: its uniform buffer, and the fog last written to it, kept from frame to frame; the
/// noise breaking it up.
pub(crate) struct GpuFogBuffer {
    buffer: Buffer,
    fog: GpuFog,
    noise: FogNoise,
}

impl GpuFogBuffer {
    /// The buffer, without fog until prepared, and the noise, made now.
    pub(crate) fn new(device: &Device, queue: &Queue) -> Self {
        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("render.fog"),
            size: FOG_SIZE,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            buffer,
            fog: GpuFog::default(),
            noise: FogNoise::new(device, queue),
        }
    }

    /// The noise breaking the fog up, which the shaders reading it bind besides the buffer.
    pub(crate) fn noise(&self) -> &FogNoise {
        &self.noise
    }

    /// Copies the fog of `volumes` the `camera` may show to the GPU, warning when there are more than it holds.
    pub(crate) fn prepare(&mut self, queue: &Queue, volumes: &FogVolumes, camera: &CameraView) {
        let in_view = self
            .fog
            .gather(volumes.as_slice(), |fog| fog.may_show(camera));
        profile_set!("render.fog_volumes", u64::from(self.fog.count));
        if in_view > MAX_FOG_VOLUMES {
            log_every!(
                REPORT_INTERVAL,
                Level::Warn,
                "{in_view} fog volumes in view, only the {MAX_FOG_VOLUMES} of the highest priorities fogging the frame"
            );
        }
        queue.write_buffer(&self.buffer, 0, bytemuck::bytes_of(&self.fog));
    }

    /// Whether a volume carrying fog is in view this frame.
    pub(crate) fn has_volumes(&self) -> bool {
        self.fog.count > 0
    }

    /// The binding of the buffer at `binding`, as a group of a shader declares it (`fog` in a shader including
    /// `shaders/fog_density.wgsl`).
    pub(crate) fn layout_entry(binding: u32, visibility: ShaderStages) -> BindGroupLayoutEntry {
        buffer_entry(binding, visibility, BufferBindingType::Uniform, FOG_SIZE)
    }

    /// The buffer bound at `binding` of a group laid out with [`layout_entry`](Self::layout_entry).
    pub(crate) fn entry(&self, binding: u32) -> BindGroupEntry<'_> {
        BindGroupEntry {
            binding,
            resource: self.buffer.as_entire_binding(),
        }
    }
}

#[cfg(test)]
mod shader_check;

#[cfg(test)]
mod tests {
    use fresnel_ecs::{Entity, World};
    use fresnel_volumes::Volume;

    use super::*;
    use crate::color::Color;
    use crate::fog::Fog;

    /// The shader's source.
    const SHADER: &str = include_str!("shaders/fog_density.wgsl");

    #[test]
    fn the_fog_s_layout_matches_the_shader() {
        // A header of 48 bytes, then the volumes, 96 bytes each: multiples of 16, as uniform arrays need.
        assert_eq!(size_of::<GpuFogVolume>(), 96);
        assert_eq!(size_of::<GpuFog>(), 48 + 96 * MAX_FOG_VOLUMES);
    }

    #[test]
    fn the_shader_s_constants_are_the_engine_s() {
        let constants = [
            format!("const MAX_FOG_VOLUMES: u32 = {MAX_FOG_VOLUMES}u;"),
            format!("const SHAPE_BOX: u32 = {}u;", GpuShape::Box as u32),
            format!(
                "const SHAPE_CYLINDER: u32 = {}u;",
                GpuShape::Cylinder as u32
            ),
            format!("const SHAPE_SPHERE: u32 = {}u;", GpuShape::Sphere as u32),
            format!(
                "const SHAPE_EVERYWHERE: u32 = {}u;",
                GpuShape::Everywhere as u32
            ),
            format!("const NAMES_DENSITY: u32 = {NAMES_DENSITY}u;"),
            format!("const NAMES_HEIGHT: u32 = {NAMES_HEIGHT}u;"),
            format!("const NAMES_FALLOFF: u32 = {NAMES_FALLOFF}u;"),
            format!("const NAMES_COLOR: u32 = {NAMES_COLOR}u;"),
            format!("const NAMES_HEIGHT_VARIATION: u32 = {NAMES_HEIGHT_VARIATION}u;"),
            format!("const NAMES_DENSITY_VARIATION: u32 = {NAMES_DENSITY_VARIATION}u;"),
            format!("const NAMES_SWIRL_SIZE: u32 = {NAMES_SWIRL_SIZE}u;"),
        ];
        for constant in constants {
            assert!(SHADER.contains(&constant), "`{constant}` missing");
        }
    }

    /// `count` fog volumes of increasing priority, each a sphere, at the origin.
    fn spheres(world: &mut World, count: i32) -> Vec<FogVolume> {
        (0..count)
            .map(|priority| FogVolume {
                entity: world.spawn(()),
                volume: Volume {
                    priority,
                    ..Volume::new(VolumeShape::Sphere { radius_m: 1.0 })
                },
                fog: Fog {
                    density: Some(priority as f32),
                    ..Fog::default()
                },
                position: Some(Vec3::ZERO),
            })
            .collect()
    }

    #[test]
    fn beyond_the_most_volumes_those_of_the_lowest_priorities_are_left_out() {
        let mut world = World::new();
        let volumes = spheres(&mut world, 40);
        let mut fog = GpuFog::default();
        assert_eq!(fog.gather(&volumes, |_| true), 40);
        assert_eq!(fog.count as usize, MAX_FOG_VOLUMES);
        assert_eq!(fog.volumes[0].density, 8.0, "the 8 lowest left out");
        assert_eq!(fog.volumes[MAX_FOG_VOLUMES - 1].density, 39.0);
        // Those out of view are not counted.
        assert_eq!(fog.gather(&volumes, |fog| fog.fog.density < Some(3.0)), 3);
        assert_eq!(fog.count, 3);
        assert_eq!(fog.volumes[2].density, 2.0);
    }

    #[test]
    fn a_volume_names_what_its_fog_names() {
        let entity: Entity = World::new().spawn(());
        let volume = GpuFogVolume::new(&FogVolume {
            entity,
            volume: Volume::new(VolumeShape::Cylinder {
                radius_m: 2.0,
                height_m: 3.0,
            }),
            fog: Fog {
                height_m: Some(0.5),
                color: Some(Color::new(0.1, 0.2, 0.3)),
                swirl_size_m: Some(3.0),
                ..Fog::default()
            },
            position: Some(Vec3::ONE),
        });
        assert_eq!(volume.named, NAMES_HEIGHT | NAMES_COLOR | NAMES_SWIRL_SIZE);
        assert_eq!(volume.swirl_size_m, 3.0);
        assert_eq!(volume.extent, Vec3::new(2.0, 2.0, 1.5));
        assert_eq!(volume.height_m, 0.5);
        assert_eq!(volume.color, Vec3::new(0.1, 0.2, 0.3));
    }
}
