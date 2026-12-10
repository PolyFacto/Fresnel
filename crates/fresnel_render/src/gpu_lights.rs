//! The frame's lights on the GPU (ADR 0043, ADR 0044): the lighting's settings, the point lights in view, and the
//! lists of the lights each tile of the screen is touched by, which the light culling fills, the lighting and the
//! output read (`shaders/light_tiles.wgsl`).

use std::mem::size_of;
use std::num::NonZeroU64;
use std::time::Duration;

use bytemuck::{Pod, Zeroable};
use fresnel_core::log::Level;
use fresnel_core::math::{UVec2, Vec3, Vec4};
use fresnel_core::{debug, log_every, profile_set};
use wgpu::{
    BindGroupEntry, BindGroupLayoutEntry, BindingType, Buffer, BufferAddress, BufferBindingType,
    BufferDescriptor, BufferUsages, Device, Limits, Queue, ShaderStages,
};

use crate::camera::CameraView;
use crate::clear_color::ClearColor;
use crate::color::{Color, luminance};
use crate::exposure::Exposure;
use crate::light::AmbientLight;
use crate::light_culling::LightCulling;
use crate::light_list::{GpuPointLight, LightList, NO_SHADOW};
use crate::shadow_casters::{Candidate, ShadowCasters, ShadowLight};

/// Pixels along each side of a tile of the light culling, a multiple of the 16 invocations along each side of its
/// workgroup (`WORKGROUP_SIDE` in `shaders/light_culling.wgsl`). Measured in
/// `docs/performance.md#tiled-light-culling-78-december-2026`.
pub(crate) const LIGHT_TILE_SIZE: u32 = 32;

/// Interval between two warnings about the frame's lights, which may repeat every frame.
const REPORT_INTERVAL: Duration = Duration::from_secs(5);

/// The frame's lighting as the shaders read it (`Lighting` in `shaders/light_tiles.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
struct GpuLighting {
    /// Towards the directional light; `w` unused.
    sun_direction: Vec4,
    /// Illuminance of a surface facing the directional light, lux, per color component; zero without one.
    sun_illuminance: Vec4,
    /// Illuminance of a surface facing up, from the sky, lux.
    sky_illuminance: Vec4,
    /// Illuminance of a surface facing down, from the ground, lux.
    ground_illuminance: Vec4,
    /// Where nothing was drawn, linear, as shown.
    clear_color: Vec4,
    /// [`Exposure::scale`].
    exposure: f32,
    point_light_count: u32,
    /// Not 0: base colors taken as white and emission left out.
    shows_light_alone: u32,
    /// Not 0: each pixel reads its tile's lights; 0: every light.
    culls_lights: u32,
    tile_columns: u32,
    tile_size: u32,
    max_lights_per_tile: u32,
    /// The channel of the shadow pass's images holding the directional light's shadows, or [`NO_SHADOW`].
    sun_shadow_channel: u32,
}

impl GpuLighting {
    /// The frame's `lights` under `exposure`, with `clear_color` where nothing was drawn; no point light.
    fn new(lights: &LightList, exposure: Exposure, clear_color: ClearColor) -> Self {
        let (sun_direction, sun_illuminance) = lights.sun().map_or((Vec3::Z, Vec3::ZERO), |sun| {
            (sun.direction(), illuminance(sun.color, sun.illuminance_lux))
        });
        let AmbientLight {
            sky,
            ground,
            illuminance_lux,
        } = *lights.ambient();
        Self {
            sun_direction: sun_direction.extend(0.0),
            sun_illuminance: sun_illuminance.extend(0.0),
            sky_illuminance: illuminance(sky, illuminance_lux).extend(0.0),
            ground_illuminance: illuminance(ground, illuminance_lux).extend(0.0),
            clear_color: clear_color.0.to_vec4(),
            exposure: exposure.scale(),
            tile_size: LIGHT_TILE_SIZE,
            sun_shadow_channel: NO_SHADOW,
            ..Self::default()
        }
    }
}

/// The illuminance of light of `color` giving `lux`, per color component.
fn illuminance(color: Color, lux: f32) -> Vec3 {
    color.to_vec3() * lux
}

/// Bytes of the lighting in its buffer.
const LIGHTING_SIZE: BufferAddress = size_of::<GpuLighting>() as BufferAddress;
/// Bytes of a point light in the lights' buffer.
const POINT_LIGHT_SIZE: BufferAddress = size_of::<GpuPointLight>() as BufferAddress;
/// Bytes of a value of the tiles' lists (a count or a light's index): the least a binding of them holds.
const TILE_VALUE_SIZE: BufferAddress = size_of::<u32>() as BufferAddress;

/// The tiles covering the screen, and how long each one's list is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TileGrid {
    /// Tiles along a row and a column: the last ones may stick out of the screen.
    tiles: UVec2,
    /// Lights a tile lists, at most.
    max_lights_per_tile: u32,
}

impl TileGrid {
    /// The tiles of a screen of `size` pixels (a side of zero counting as one), each listing
    /// `max_lights_per_tile` lights at most.
    fn new(size: UVec2, max_lights_per_tile: u32) -> Self {
        Self {
            tiles: UVec2::new(
                size.x.max(1).div_ceil(LIGHT_TILE_SIZE),
                size.y.max(1).div_ceil(LIGHT_TILE_SIZE),
            ),
            max_lights_per_tile,
        }
    }

    /// Bytes of the lists of every tile: for each, its count then its lights.
    fn bytes(self) -> BufferAddress {
        BufferAddress::from(self.tiles.x)
            * BufferAddress::from(self.tiles.y)
            * (BufferAddress::from(self.max_lights_per_tile) + 1)
            * TILE_VALUE_SIZE
    }

    /// The grid with the most lights per tile, at most this one's, whose lists fit in a buffer of `max_bytes`
    /// bytes that shaders bind, and 1 at least.
    fn fitting(self, max_bytes: BufferAddress) -> Self {
        let tiles = BufferAddress::from(self.tiles.x) * BufferAddress::from(self.tiles.y);
        let most = (max_bytes / (tiles * TILE_VALUE_SIZE)).saturating_sub(1);
        let most = u32::try_from(most).unwrap_or(u32::MAX).max(1);
        Self {
            max_lights_per_tile: self.max_lights_per_tile.clamp(1, most),
            ..self
        }
    }
}

/// The frame's lights on the GPU: the lighting's settings, the point lights in view, the tiles' lists.
pub(crate) struct GpuLights {
    lighting: Buffer,
    point_lights: Buffer,
    /// Point lights [`point_lights`](Self::point_lights) holds.
    capacity: u32,
    tiles: Buffer,
    grid: TileGrid,
    /// The frame's point lights in view, at most the most lighting a frame: kept from frame to frame.
    in_view: Vec<GpuPointLight>,
    /// Whether base colors are taken as white and emission left out.
    shows_light_alone: bool,
    /// The lights casting shadows, each in a channel of the shadow pass's images.
    casters: ShadowCasters,
}

impl GpuLights {
    /// The buffers for a screen of `size` pixels under the default [`LightCulling`].
    pub(crate) fn new(device: &Device, size: UVec2) -> Self {
        let culling = LightCulling::default();
        let grid = TileGrid::new(size, culling.max_lights_per_tile);
        Self {
            lighting: create_buffer(
                device,
                "render.lighting",
                LIGHTING_SIZE,
                BufferUsages::UNIFORM,
            ),
            point_lights: create_point_lights(device, culling.max_point_lights),
            capacity: culling.max_point_lights,
            tiles: create_tiles(device, grid),
            grid,
            in_view: Vec::new(),
            shows_light_alone: false,
            casters: ShadowCasters::default(),
        }
    }

    /// Takes base colors as white and leaves emission out, to show the light alone, or not.
    #[cfg(feature = "dev")]
    pub(crate) fn show_light_alone(&mut self, shows_light_alone: bool) {
        self.shows_light_alone = shows_light_alone;
    }

    /// Copies the frame's `lights` to the GPU for a screen of `size` pixels seen through `camera`, under `culling`,
    /// `exposure`, with `clear_color` where nothing was drawn. Makes the buffers again when the size or the limits
    /// changed: returns whether it did, in which case the passes reading them must bind them again.
    pub(crate) fn prepare(
        &mut self,
        device: &Device,
        queue: &Queue,
        frame: &LightFrame<'_>,
    ) -> bool {
        let limits = device.limits();
        let max_point_lights = frame
            .culling
            .max_point_lights
            .min(most_point_lights(&limits));
        let grid = TileGrid::new(frame.size, frame.culling.max_lights_per_tile)
            .fitting(limits.max_storage_buffer_binding_size);
        if grid.max_lights_per_tile != frame.culling.max_lights_per_tile {
            log_every!(
                REPORT_INTERVAL,
                Level::Warn,
                "`LightCulling::max_lights_per_tile` of {} is not from 1 to what the GPU's buffers hold at \
                 {}×{} px: {} instead",
                frame.culling.max_lights_per_tile,
                frame.size.x,
                frame.size.y,
                grid.max_lights_per_tile
            );
        }
        let mut is_remade = false;
        if grid != self.grid {
            self.grid = grid;
            self.tiles = create_tiles(device, grid);
            is_remade = true;
        }
        if max_point_lights != self.capacity {
            self.capacity = max_point_lights;
            self.point_lights = create_point_lights(device, max_point_lights);
            is_remade = true;
        }
        self.gather_in_view(frame);
        if !self.in_view.is_empty() {
            queue.write_buffer(&self.point_lights, 0, bytemuck::cast_slice(&self.in_view));
        }
        let lighting = GpuLighting {
            sun_shadow_channel: channel_code(self.casters.sun_channel()),
            point_light_count: u32::try_from(self.in_view.len()).expect("at most `capacity`"),
            shows_light_alone: u32::from(self.shows_light_alone),
            culls_lights: u32::from(frame.culling.is_enabled),
            tile_columns: grid.tiles.x,
            max_lights_per_tile: grid.max_lights_per_tile,
            ..GpuLighting::new(frame.lights, frame.exposure, frame.clear_color)
        };
        queue.write_buffer(&self.lighting, 0, bytemuck::bytes_of(&lighting));
        is_remade
    }

    /// Keeps the point lights of the frame's lights that its camera may show, the brightest first, as many as the
    /// buffer holds, and warns when there are more; chooses those casting shadows among them and the directional
    /// light.
    fn gather_in_view(&mut self, frame: &LightFrame<'_>) {
        self.in_view.clear();
        self.casters.clear();
        if let Some(sun) = frame.lights.sun() {
            let illuminance = illuminance(sun.color, sun.illuminance_lux);
            self.casters
                .offer(Candidate::sun(sun.direction(), luminance(illuminance)));
        }
        let mut count = 0_usize;
        for entry in frame.lights.point_lights() {
            let light = &entry.light;
            if frame.camera.may_show_sphere(light.position, light.range_m) {
                count += 1;
                if self.in_view.len() < self.capacity as usize {
                    if entry.casts_shadows {
                        self.casters.offer(Candidate::point(
                            entry.id,
                            self.in_view.len(),
                            light,
                            frame.target,
                        ));
                    }
                    self.in_view.push(*light);
                }
            }
        }
        self.casters
            .choose(frame.max_shadowed_lights, frame.shadow_fade);
        for (channel, light) in self.casters.channels().iter().enumerate() {
            if let Some(ShadowLight::Point { index, .. }) = light.map(|channel| channel.light) {
                self.in_view[index].shadow_channel = channel_code(Some(channel));
            }
        }
        profile_set!("render.lights", self.in_view.len() as u64);
        if count > self.in_view.len() {
            log_every!(
                REPORT_INTERVAL,
                Level::Warn,
                "{count} point lights in view, only the brightest {} lighting the frame: \
                 `LightCulling::max_point_lights`",
                self.in_view.len()
            );
        }
    }

    /// The lighting's settings, a uniform buffer of [`LIGHTING_SIZE`] bytes.
    pub(crate) fn lighting(&self) -> &Buffer {
        &self.lighting
    }

    /// The point lights in view, a storage buffer of [`POINT_LIGHT_SIZE`] bytes each.
    pub(crate) fn point_lights(&self) -> &Buffer {
        &self.point_lights
    }

    /// The tiles' lists, a storage buffer of `u32`.
    pub(crate) fn tiles(&self) -> &Buffer {
        &self.tiles
    }

    /// Tiles along a row and a column of the screen: the culling's workgroups.
    pub(crate) fn tile_grid(&self) -> UVec2 {
        self.grid.tiles
    }

    /// Lights a tile lists, at most.
    pub(crate) fn max_lights_per_tile(&self) -> u32 {
        self.grid.max_lights_per_tile
    }

    /// The lights casting shadows this frame, each in its channel.
    pub(crate) fn casters(&self) -> &ShadowCasters {
        &self.casters
    }
}

/// `channel` as the shaders read it: [`NO_SHADOW`] for none.
fn channel_code(channel: Option<usize>) -> u32 {
    channel.map_or(NO_SHADOW, |channel| {
        u32::try_from(channel).expect("one of a few channels")
    })
}

/// What [`GpuLights::prepare`] copies to the GPU.
pub(crate) struct LightFrame<'a> {
    pub(crate) lights: &'a LightList,
    pub(crate) culling: LightCulling,
    pub(crate) camera: &'a CameraView,
    /// The screen's physical pixels.
    pub(crate) size: UVec2,
    /// Where the camera looks: the lights lighting most there cast shadows.
    pub(crate) target: Vec3,
    pub(crate) exposure: Exposure,
    pub(crate) clear_color: ClearColor,
    /// Lights casting shadows at once, at most: 0 for no shadows.
    pub(crate) max_shadowed_lights: usize,
    /// The share of a whole fade of a light's shadows the frame lasts
    /// ([`SHADOW_FADE_SECS`](crate::shadow_casters::SHADOW_FADE_SECS)): 1 or more for none.
    pub(crate) shadow_fade: f32,
}

/// A buffer binding of a layout, seen by `visibility`, of `ty`, of `size` bytes at least.
pub(crate) fn buffer_entry(
    binding: u32,
    visibility: ShaderStages,
    ty: BufferBindingType,
    size: BufferAddress,
) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility,
        ty: BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: NonZeroU64::new(size),
        },
        count: None,
    }
}

/// How a shader seen by `visibility` declares the frame's lights from binding `first` on: the lighting (a
/// uniform), the point lights (read-only storage) and the tiles' lists (storage, `tiles` of them).
pub(crate) fn lights_layout_entries(
    first: u32,
    visibility: ShaderStages,
    tiles: BufferBindingType,
) -> [BindGroupLayoutEntry; 3] {
    let read_only = BufferBindingType::Storage { read_only: true };
    [
        buffer_entry(first, visibility, BufferBindingType::Uniform, LIGHTING_SIZE),
        buffer_entry(first + 1, visibility, read_only, POINT_LIGHT_SIZE),
        buffer_entry(first + 2, visibility, tiles, TILE_VALUE_SIZE),
    ]
}

/// The entries binding `lights` from binding `first` on, as [`lights_layout_entries`] declares them.
pub(crate) fn lights_entries(first: u32, lights: &GpuLights) -> [BindGroupEntry<'_>; 3] {
    fn entry(binding: u32, buffer: &Buffer) -> BindGroupEntry<'_> {
        BindGroupEntry {
            binding,
            resource: buffer.as_entire_binding(),
        }
    }
    [
        entry(first, lights.lighting()),
        entry(first + 1, lights.point_lights()),
        entry(first + 2, lights.tiles()),
    ]
}

/// The most point lights a storage buffer that shaders bind holds under `limits`.
fn most_point_lights(limits: &Limits) -> u32 {
    u32::try_from(limits.max_storage_buffer_binding_size / POINT_LIGHT_SIZE).unwrap_or(u32::MAX)
}

/// A buffer of `size` bytes, named `label`, used as `usage`, which the frame's data are copied into.
fn create_buffer(device: &Device, label: &str, size: BufferAddress, usage: BufferUsages) -> Buffer {
    device.create_buffer(&BufferDescriptor {
        label: Some(label),
        size,
        usage: usage | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// The buffer of `capacity` point lights; room for one at least, since a binding is never empty.
fn create_point_lights(device: &Device, capacity: u32) -> Buffer {
    debug!("point lights' buffer made for {capacity} lights");
    let size = POINT_LIGHT_SIZE * BufferAddress::from(capacity.max(1));
    create_buffer(device, "render.point_lights", size, BufferUsages::STORAGE)
}

/// The buffer of the lists of `grid`'s tiles.
fn create_tiles(device: &Device, grid: TileGrid) -> Buffer {
    debug!(
        "light tiles' buffer made for {}×{} tiles of {} lights: {} KiB",
        grid.tiles.x,
        grid.tiles.y,
        grid.max_lights_per_tile,
        grid.bytes() >> 10
    );
    create_buffer(
        device,
        "render.light_tiles",
        grid.bytes(),
        BufferUsages::STORAGE,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::light::DirectionalLight;
    use crate::quality::QualityPreset;

    #[test]
    fn layouts_match_the_shader() {
        // Five `vec4<f32>`, an `f32` and seven `u32`.
        assert_eq!(LIGHTING_SIZE, 112);
        // A `vec3<f32>` and an `f32`, then a `vec3<f32>` and a `u32`.
        assert_eq!(POINT_LIGHT_SIZE, 32);
    }

    #[test]
    fn a_tile_is_a_workgroup_of_the_culling() {
        // `WORKGROUP_SIDE` in `shaders/light_culling.wgsl`: 256 invocations, the most at WebGPU's default limits.
        let side = 16;
        let invocations = side * side;
        let limits = Limits::default();
        assert!(invocations <= limits.max_compute_invocations_per_workgroup);
        assert!(side <= limits.max_compute_workgroup_size_x);
        assert!(side <= limits.max_compute_workgroup_size_y);
        // `MASK_WORDS` in `shaders/light_culling.wgsl`: a bit per invocation.
        assert!(invocations <= 8 * u32::BITS);
        assert_eq!(
            LIGHT_TILE_SIZE % side,
            0,
            "each invocation reads whole rows"
        );
        assert!(
            include_str!("shaders/light_culling.wgsl")
                .contains(&format!("const WORKGROUP_SIDE: u32 = {side}u;"))
        );
    }

    #[test]
    fn tiles_cover_the_whole_screen() {
        let grid = TileGrid::new(UVec2::new(1920, 1080), 256);
        let tiles = UVec2::new(
            1920_u32.div_ceil(LIGHT_TILE_SIZE),
            1080_u32.div_ceil(LIGHT_TILE_SIZE),
        );
        assert_eq!(grid.tiles, tiles);
        assert_eq!(grid.bytes(), u64::from(tiles.x * tiles.y) * 257 * 4);
        assert_eq!(TileGrid::new(UVec2::ZERO, 1).tiles, UVec2::ONE);
    }

    #[test]
    fn every_preset_s_lists_fit_every_screen_up_to_8k() {
        let max_bytes = Limits::default().max_storage_buffer_binding_size;
        for preset in QualityPreset::ALL {
            let culling = preset.quality().light_culling;
            let grid = TileGrid::new(UVec2::new(7680, 4320), culling.max_lights_per_tile);
            assert!(grid.bytes() <= max_bytes, "{preset}");
            assert_eq!(grid.fitting(max_bytes), grid, "{preset}");
            assert!(
                culling.max_point_lights <= most_point_lights(&Limits::default()),
                "{preset}"
            );
        }
    }

    #[test]
    fn lists_too_long_for_the_gpu_are_shortened() {
        let grid = TileGrid::new(UVec2::new(1920, 1080), 1_000_000);
        let max_bytes = Limits::default().max_storage_buffer_binding_size;
        let fitting = grid.fitting(max_bytes);
        assert!(fitting.bytes() <= max_bytes);
        assert!(fitting.max_lights_per_tile > 1_000);
        assert_eq!(grid.fitting(0).max_lights_per_tile, 1);
    }

    #[test]
    fn lights_reach_the_gpu_in_lux() {
        let lights = LightList::default();
        let lighting = GpuLighting::new(&lights, Exposure::default(), ClearColor::default());
        assert_eq!(lighting.sun_illuminance, Vec4::ZERO, "no sun");
        let ambient = AmbientLight::default();
        assert_eq!(
            lighting.sky_illuminance.truncate(),
            Vec3::splat(ambient.illuminance_lux)
        );

        let sun = DirectionalLight {
            color: Color::new(1.0, 0.5, 0.0),
            illuminance_lux: 100.0,
            ..DirectionalLight::default()
        };
        assert_eq!(
            illuminance(sun.color, sun.illuminance_lux),
            Vec3::new(100.0, 50.0, 0.0)
        );
    }
}
