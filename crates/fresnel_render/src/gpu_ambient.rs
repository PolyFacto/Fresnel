//! The frame's ambient light on the GPU (ADR 0084): the scene's [`AmbientLight`](crate::AmbientLight) and the volumes
//! carrying one the camera may show, their shapes and margins (`gpu_volumes.rs`) and their light, in a uniform buffer
//! the lighting and the volumetric fog read (`shaders/ambient_light.wgsl`), blending them at each lit point.

use std::mem::size_of;
use std::time::Duration;

use bytemuck::{Pod, Zeroable};
use fresnel_core::log::Level;
use fresnel_core::math::Vec3;
use fresnel_core::{log_every, profile_set};
use fresnel_volumes::{VolumeEffect, VolumeShape};
use wgpu::{
    BindGroupEntry, BindGroupLayoutEntry, Buffer, BufferAddress, BufferBindingType,
    BufferDescriptor, BufferUsages, Device, Queue, ShaderStages,
};

use crate::ambient_light::{AmbientLight, AmbientVolumes, BlendedAmbientLight};
use crate::camera::CameraView;
use crate::gpu_lights::{buffer_binding, buffer_entry};
use crate::gpu_volumes::{GpuVolumeShape, gather_in_view, named_flags};
use crate::placed_volume::PlacedVolume;

/// The most volumes carrying an ambient light a frame draws, the scene's light apart (`MAX_AMBIENT_VOLUMES` in
/// `shaders/ambient_light.wgsl`): a level holds a few. Beyond, those of the lowest priorities are left out, those the
/// others cover.
pub(crate) const MAX_AMBIENT_VOLUMES: usize = 32;

/// Interval between two warnings about too many ambient lights in view, which may repeat every frame.
const REPORT_INTERVAL: Duration = Duration::from_secs(5);

/// The fields a volume names (`NAMES_*` in `shaders/ambient_light.wgsl`).
const NAMES_SKY: u32 = 1;
const NAMES_GROUND: u32 = 2;
const NAMES_ILLUMINANCE: u32 = 4;

/// A volume carrying an ambient light as the shader reads it (`AmbientVolume` in `shaders/ambient_light.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
struct GpuAmbientVolume {
    shape: GpuVolumeShape,
    /// The fields it names, as [`named`](Self::named) says; zero for the others.
    sky: Vec3,
    /// `NAMES_*`.
    named: u32,
    ground: Vec3,
    illuminance_lux: f32,
}

impl GpuAmbientVolume {
    /// `placed` as the shader reads it.
    fn new(placed: &PlacedVolume<AmbientLight>) -> Self {
        let light = &placed.carried;
        Self {
            shape: GpuVolumeShape::new(&placed.volume, placed.position),
            sky: light.sky.map_or(Vec3::ZERO, |sky| sky.to_vec3()),
            named: named_flags([
                (light.sky.is_some(), NAMES_SKY),
                (light.ground.is_some(), NAMES_GROUND),
                (light.illuminance_lux.is_some(), NAMES_ILLUMINANCE),
            ]),
            ground: light.ground.map_or(Vec3::ZERO, |ground| ground.to_vec3()),
            illuminance_lux: light.illuminance_lux.unwrap_or_default(),
        }
    }
}

/// The frame's ambient light as the shader reads it (`Ambient` in `shaders/ambient_light.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
struct GpuAmbient {
    /// What every point starts from: the engine's defaults ([`BlendedAmbientLight::default`]), then the scene's
    /// light and the volumes standing everywhere under every other.
    base_sky: Vec3,
    /// Volumes in [`volumes`](Self::volumes).
    count: u32,
    base_ground: Vec3,
    base_illuminance_lux: f32,
    /// The other volumes in view, in the order they apply.
    volumes: [GpuAmbientVolume; MAX_AMBIENT_VOLUMES],
}

impl Default for GpuAmbient {
    /// No volume, the engine's defaults.
    fn default() -> Self {
        let mut ambient = Self::zeroed();
        ambient.set_base(BlendedAmbientLight::default());
        ambient
    }
}

impl GpuAmbient {
    /// Starts every point's blend from `base`.
    fn set_base(&mut self, base: BlendedAmbientLight) {
        self.base_sky = base.sky.to_vec3();
        self.base_ground = base.ground.to_vec3();
        self.base_illuminance_lux = base.illuminance_lux;
    }

    /// The ambient light of `volumes`, in the order they apply, the camera may show (`may_show`): the last
    /// [`MAX_AMBIENT_VOLUMES`], of the highest priorities. Returns how many it may show.
    ///
    /// The volumes standing everywhere that apply before every other (the scene's light, a global volume under the
    /// places) weigh the same at every point: they are blended here, once, into the base the shader starts from, so
    /// that a scene without places costs its pixels no volume.
    fn gather(
        &mut self,
        volumes: &[PlacedVolume<AmbientLight>],
        may_show: impl Fn(&PlacedVolume<AmbientLight>) -> bool,
    ) -> usize {
        let everywhere = volumes
            .iter()
            .take_while(|placed| placed.volume.shape == VolumeShape::Everywhere)
            .count();
        let (under, placed) = volumes.split_at(everywhere);
        let mut base = BlendedAmbientLight::default();
        for volume in under {
            volume.carried.blend_into(&mut base, 1.0);
        }
        self.set_base(base);
        let gathered = gather_in_view(&mut self.volumes, placed, may_show, GpuAmbientVolume::new);
        self.count = gathered.stored;
        gathered.in_view
    }
}

/// Bytes of the ambient light in its buffer.
const AMBIENT_SIZE: BufferAddress = size_of::<GpuAmbient>() as BufferAddress;

/// The frame's ambient light on the GPU: its uniform buffer, and the light last written to it, kept from frame to
/// frame.
pub(crate) struct GpuAmbientBuffer {
    buffer: Buffer,
    ambient: GpuAmbient,
}

impl GpuAmbientBuffer {
    /// The buffer, holding nothing until prepared.
    pub(crate) fn new(device: &Device) -> Self {
        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("render.ambient"),
            size: AMBIENT_SIZE,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            buffer,
            ambient: GpuAmbient::default(),
        }
    }

    /// Copies the ambient light of `volumes` the `camera` may show to the GPU, warning when there are more than it
    /// holds.
    pub(crate) fn prepare(&mut self, queue: &Queue, volumes: &AmbientVolumes, camera: &CameraView) {
        let in_view = self
            .ambient
            .gather(volumes.as_slice(), |placed| placed.may_show(camera));
        profile_set!("render.ambient_volumes", u64::from(self.ambient.count));
        if in_view > MAX_AMBIENT_VOLUMES {
            log_every!(
                REPORT_INTERVAL,
                Level::Warn,
                "{in_view} ambient lights in view, only the {MAX_AMBIENT_VOLUMES} of the highest priorities lighting \
                 the frame"
            );
        }
        queue.write_buffer(&self.buffer, 0, bytemuck::bytes_of(&self.ambient));
    }

    /// The binding of the buffer at `binding`, as a group of a shader declares it (`ambient` in a shader including
    /// `shaders/ambient_light.wgsl`).
    pub(crate) fn layout_entry(binding: u32, visibility: ShaderStages) -> BindGroupLayoutEntry {
        buffer_entry(
            binding,
            visibility,
            BufferBindingType::Uniform,
            AMBIENT_SIZE,
        )
    }

    /// The buffer bound at `binding` of a group laid out with [`layout_entry`](Self::layout_entry).
    pub(crate) fn entry(&self, binding: u32) -> BindGroupEntry<'_> {
        buffer_binding(binding, &self.buffer)
    }
}

#[cfg(test)]
mod shader_check;

#[cfg(test)]
mod tests {
    use fresnel_ecs::World;
    use fresnel_volumes::{Volume, VolumeShape};

    use super::*;
    use crate::color::Color;

    #[test]
    fn the_ambient_light_s_layout_and_constants_are_the_shader_s() {
        // A header of 32 bytes, then the volumes, 80 bytes each: multiples of 16, as uniform arrays need.
        assert_eq!(size_of::<GpuAmbientVolume>(), 80);
        assert_eq!(size_of::<GpuAmbient>(), 32 + 80 * MAX_AMBIENT_VOLUMES);
        let shader = include_str!("shaders/ambient_light.wgsl");
        for constant in [
            format!("const MAX_AMBIENT_VOLUMES: u32 = {MAX_AMBIENT_VOLUMES}u;"),
            format!("const NAMES_SKY: u32 = {NAMES_SKY}u;"),
            format!("const NAMES_GROUND: u32 = {NAMES_GROUND}u;"),
            format!("const NAMES_ILLUMINANCE: u32 = {NAMES_ILLUMINANCE}u;"),
        ] {
            assert!(shader.contains(&constant), "`{constant}` missing");
        }
    }

    #[test]
    fn a_volume_names_what_its_light_names() {
        let sky = Color::new(0.1, 0.2, 0.3);
        let volume = GpuAmbientVolume::new(&PlacedVolume {
            entity: World::new().spawn(()),
            volume: Volume::new(VolumeShape::Sphere { radius_m: 2.0 }),
            carried: AmbientLight {
                sky: Some(sky),
                illuminance_lux: Some(5.0),
                ..AmbientLight::default()
            },
            position: Some(Vec3::ONE),
        });
        assert_eq!(volume.named, NAMES_SKY | NAMES_ILLUMINANCE);
        assert_eq!(
            (volume.sky, volume.ground, volume.illuminance_lux),
            (sky.to_vec3(), Vec3::ZERO, 5.0)
        );
    }

    #[test]
    fn without_any_light_the_gpu_holds_the_neutral_one() {
        let ambient = GpuAmbient::default();
        let neutral = BlendedAmbientLight::default();
        assert_eq!(ambient.count, 0);
        assert_eq!(ambient.base_sky, Vec3::ONE);
        assert_eq!(ambient.base_illuminance_lux, neutral.illuminance_lux);
    }

    #[test]
    fn what_stands_everywhere_under_the_places_costs_no_volume() {
        let mut world = World::new();
        let mut placed = |shape, illuminance_lux| PlacedVolume {
            entity: world.spawn(()),
            volume: Volume::new(shape),
            carried: AmbientLight {
                illuminance_lux: Some(illuminance_lux),
                ..AmbientLight::default()
            },
            position: Some(Vec3::ZERO),
        };
        let volumes = [
            placed(VolumeShape::Everywhere, 20.0),
            placed(VolumeShape::Sphere { radius_m: 1.0 }, 5.0),
            placed(VolumeShape::Everywhere, 80.0),
        ];
        let mut ambient = GpuAmbient::default();
        assert_eq!(ambient.gather(&volumes, |_| true), 2);
        // The scene's light is the base; the volume standing everywhere over the sphere stays one, applied after it.
        assert_eq!((ambient.base_illuminance_lux, ambient.count), (20.0, 2));
        assert_eq!(ambient.volumes[1].illuminance_lux, 80.0);
        // Without the scene's light, the base is the engine's again.
        ambient.gather(&volumes[1..], |_| true);
        assert_eq!(
            ambient.base_illuminance_lux,
            BlendedAmbientLight::default().illuminance_lux
        );
    }
}
