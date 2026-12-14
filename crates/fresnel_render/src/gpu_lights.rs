//! The frame's lights on the GPU (ADR 0043, ADR 0044, ADR 0079): the lighting's settings, the point, spot and area
//! lights in view (their bounding spheres, what the lighting reads of each, their shapes), and the lists of the
//! lights each tile of the screen is touched by, which the light culling fills, the lighting and the output read
//! (`shaders/light_tiles.wgsl`).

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
use crate::light_list::{GpuLight, GpuLightShape, LightEntry, LightKind, LightList, NO_SHADOW};
use crate::shadow_slots::{Candidate, MAX_SHADOW_SLOTS, ShadowLight, ShadowSlots};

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
    light_count: u32,
    /// Not 0: base colors taken as white and emission left out.
    shows_light_alone: u32,
    /// Not 0: each pixel reads its tile's lights; 0: every light.
    culls_lights: u32,
    tile_columns: u32,
    tile_size: u32,
    max_lights_per_tile: u32,
    /// The slot of the shadows holding the directional light's shadows, or [`NO_SHADOW`].
    sun_shadow_slot: u32,
}

impl GpuLighting {
    /// The frame's `lights` under `exposure`, with `clear_color` where nothing was drawn; no light at a place.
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
            sun_shadow_slot: NO_SHADOW,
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
/// Bytes of a light's bounding sphere, its record and its shape, each in its buffer.
const SPHERE_SIZE: BufferAddress = size_of::<Vec4>() as BufferAddress;
const LIGHT_SIZE: BufferAddress = size_of::<GpuLight>() as BufferAddress;
const SHAPE_SIZE: BufferAddress = size_of::<GpuLightShape>() as BufferAddress;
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

/// The buffers of the lights in view: for each light, at the same index, its bounding sphere, its record, its shape.
struct RecordBuffers {
    spheres: Buffer,
    lights: Buffer,
    shapes: Buffer,
}

impl RecordBuffers {
    /// The buffers of `capacity` lights; room for one at least, since a binding is never empty.
    fn new(device: &Device, capacity: u32) -> Self {
        debug!("lights' buffers made for {capacity} lights");
        let buffer = |label, size: BufferAddress| {
            let size = size * BufferAddress::from(capacity.max(1));
            create_buffer(device, label, size, BufferUsages::STORAGE)
        };
        Self {
            spheres: buffer("render.light_spheres", SPHERE_SIZE),
            lights: buffer("render.lights", LIGHT_SIZE),
            shapes: buffer("render.light_shapes", SHAPE_SIZE),
        }
    }
}

/// The frame's lights in view, as [`RecordBuffers`] hold them: kept from frame to frame.
#[derive(Default)]
struct Records {
    spheres: Vec<Vec4>,
    lights: Vec<GpuLight>,
    shapes: Vec<GpuLightShape>,
}

impl Records {
    fn clear(&mut self) {
        self.spheres.clear();
        self.lights.clear();
        self.shapes.clear();
    }

    /// Adds `entry`'s records.
    fn push(&mut self, entry: &LightEntry) {
        self.spheres.push(entry.culled_sphere());
        self.lights.push(entry.light);
        self.shapes.push(entry.shape);
    }

    fn len(&self) -> usize {
        self.lights.len()
    }

    /// Copies them to `buffers`.
    fn write(&self, queue: &Queue, buffers: &RecordBuffers) {
        if self.lights.is_empty() {
            return;
        }
        queue.write_buffer(&buffers.spheres, 0, bytemuck::cast_slice(&self.spheres));
        queue.write_buffer(&buffers.lights, 0, bytemuck::cast_slice(&self.lights));
        queue.write_buffer(&buffers.shapes, 0, bytemuck::cast_slice(&self.shapes));
    }
}

/// The frame's lights on the GPU: the lighting's settings, the point, spot and area lights in view, the tiles' lists.
pub(crate) struct GpuLights {
    lighting: Buffer,
    records: RecordBuffers,
    /// Lights [`records`](Self::records) holds.
    capacity: u32,
    tiles: Buffer,
    grid: TileGrid,
    /// The frame's lights in view, at most the most lighting a frame.
    in_view: Records,
    /// Whether base colors are taken as white and emission left out.
    shows_light_alone: bool,
    /// Whether an area light is among [`in_view`](Self::in_view).
    has_area_lights: bool,
    /// The lights casting shadows, each in its slot.
    shadow_slots: ShadowSlots,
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
            records: RecordBuffers::new(device, culling.max_lights),
            capacity: culling.max_lights,
            tiles: create_tiles(device, grid),
            grid,
            in_view: Records::default(),
            shows_light_alone: false,
            has_area_lights: false,
            shadow_slots: ShadowSlots::default(),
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
        let max_lights = frame.culling.max_lights.min(most_lights(&limits));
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
        if max_lights != self.capacity {
            self.capacity = max_lights;
            self.records = RecordBuffers::new(device, max_lights);
            is_remade = true;
        }
        self.gather_in_view(frame);
        self.in_view.write(queue, &self.records);
        let lighting = GpuLighting {
            sun_shadow_slot: slot_code(self.shadow_slots.sun_slot()),
            light_count: u32::try_from(self.in_view.len()).expect("at most `capacity`"),
            shows_light_alone: u32::from(self.shows_light_alone),
            culls_lights: u32::from(frame.culling.is_enabled),
            tile_columns: grid.tiles.x,
            max_lights_per_tile: grid.max_lights_per_tile,
            ..GpuLighting::new(frame.lights, frame.exposure, frame.clear_color)
        };
        queue.write_buffer(&self.lighting, 0, bytemuck::bytes_of(&lighting));
        is_remade
    }

    /// Keeps the point, spot and area lights of the frame's lights that its camera may show (what they light, against
    /// the view's box), the brightest first, as many as the buffer holds, and warns when there are more; gives a
    /// shadow slot to the directional light and to those of them casting shadows, while the shadows are on.
    fn gather_in_view(&mut self, frame: &LightFrame<'_>) {
        self.in_view.clear();
        self.shadow_slots.clear();
        if let Some(sun) = frame.lights.sun()
            && frame.casts_shadows
        {
            let illuminance = luminance(illuminance(sun.color, sun.illuminance_lux));
            if illuminance > 0.0 {
                self.shadow_slots
                    .offer(Candidate::sun(sun.direction(), illuminance));
            }
        }
        let mut count = 0_usize;
        for entry in frame.lights.lights() {
            if frame
                .camera
                .may_show_sphere(entry.sphere.truncate(), entry.sphere.w)
            {
                count += 1;
                if self.in_view.len() < self.capacity as usize {
                    if entry.casts_shadows && frame.casts_shadows {
                        self.shadow_slots
                            .offer(Candidate::point(entry, self.in_view.len()));
                    }
                    self.in_view.push(entry);
                }
            }
        }
        self.has_area_lights = self
            .in_view
            .lights
            .iter()
            .any(|light| light.kind() == LightKind::Area);
        self.shadow_slots.assign();
        for (slot, held) in self.shadow_slots.slots().iter().enumerate() {
            if let Some(ShadowLight::Point { index, .. }) = held.map(|held| held.light) {
                self.in_view.lights[index].set_shadow_slot(slot_code(Some(slot)));
            }
        }
        let left_out = self.shadow_slots.left_out();
        if left_out > 0 {
            log_every!(
                REPORT_INTERVAL,
                Level::Warn,
                "{left_out} lights casting shadows in view beyond the {MAX_SHADOW_SLOTS} the shadows hold: they \
                 light without their shadows"
            );
        }
        profile_set!("render.lights", self.in_view.len() as u64);
        if count > self.in_view.len() {
            log_every!(
                REPORT_INTERVAL,
                Level::Warn,
                "{count} lights in view, only the brightest {} lighting the frame: `LightCulling::max_lights`",
                self.in_view.len()
            );
        }
    }

    /// Whether an area light is in view this frame: the lighting needs its code.
    pub(crate) fn has_area_lights(&self) -> bool {
        self.has_area_lights
    }

    /// Tiles along a row and a column of the screen: the culling's workgroups.
    pub(crate) fn tile_grid(&self) -> UVec2 {
        self.grid.tiles
    }

    /// Lights a tile lists, at most.
    pub(crate) fn max_lights_per_tile(&self) -> u32 {
        self.grid.max_lights_per_tile
    }

    /// The lights casting shadows this frame, each in its slot.
    pub(crate) fn shadow_slots(&self) -> &ShadowSlots {
        &self.shadow_slots
    }
}

/// `slot` as the shaders read it: [`NO_SHADOW`] for none.
fn slot_code(slot: Option<usize>) -> u32 {
    slot.map_or(NO_SHADOW, |slot| {
        u32::try_from(slot).expect("one of a few slots")
    })
}

/// What [`GpuLights::prepare`] copies to the GPU.
pub(crate) struct LightFrame<'a> {
    pub(crate) lights: &'a LightList,
    pub(crate) culling: LightCulling,
    pub(crate) camera: &'a CameraView,
    /// The screen's physical pixels.
    pub(crate) size: UVec2,
    pub(crate) exposure: Exposure,
    pub(crate) clear_color: ClearColor,
    /// Whether the shadows are on: the lights casting them take a slot.
    pub(crate) casts_shadows: bool,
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

/// The whole of `buffer`, bound at `binding`.
pub(crate) fn buffer_binding(binding: u32, buffer: &Buffer) -> BindGroupEntry<'_> {
    BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

/// A buffer of the frame's lights, as shaders bind it.
#[derive(Clone, Copy, Debug)]
pub(crate) enum LightBuffer {
    /// The lighting's settings, a uniform (`Lighting` in `shaders/light_tiles.wgsl`).
    Lighting,
    /// The bounding sphere of each light in view, a `vec4<f32>`: what the culling tests.
    Spheres,
    /// What the lighting reads of each light in view (`Light`).
    Lights,
    /// The shape of each light in view (`LightShape`), which the lighting reads for spots and area lights, and the
    /// culling for area lights.
    Shapes,
    /// The tiles' lists, which the culling writes and the others read.
    Tiles { is_written: bool },
}

impl LightBuffer {
    /// How shaders declare it.
    fn binding_type(self) -> BufferBindingType {
        match self {
            Self::Lighting => BufferBindingType::Uniform,
            Self::Tiles { is_written } => BufferBindingType::Storage {
                read_only: !is_written,
            },
            Self::Spheres | Self::Lights | Self::Shapes => {
                BufferBindingType::Storage { read_only: true }
            }
        }
    }

    /// The least a binding of it holds: one value.
    fn min_size(self) -> BufferAddress {
        match self {
            Self::Lighting => LIGHTING_SIZE,
            Self::Spheres => SPHERE_SIZE,
            Self::Lights => LIGHT_SIZE,
            Self::Shapes => SHAPE_SIZE,
            Self::Tiles { .. } => TILE_VALUE_SIZE,
        }
    }
}

/// How a shader seen by `visibility` declares `buffers` of the frame's lights, from binding `first` on.
pub(crate) fn lights_layout_entries<const N: usize>(
    first: u32,
    visibility: ShaderStages,
    buffers: [LightBuffer; N],
) -> [BindGroupLayoutEntry; N] {
    let mut binding = first;
    buffers.map(|buffer| {
        let entry = buffer_entry(
            binding,
            visibility,
            buffer.binding_type(),
            buffer.min_size(),
        );
        binding += 1;
        entry
    })
}

/// The entries binding `buffers` of `lights` from binding `first` on, as [`lights_layout_entries`] declares them.
pub(crate) fn lights_entries<const N: usize>(
    first: u32,
    lights: &GpuLights,
    buffers: [LightBuffer; N],
) -> [BindGroupEntry<'_>; N] {
    let mut binding = first;
    buffers.map(|buffer| {
        let resource = match buffer {
            LightBuffer::Lighting => &lights.lighting,
            LightBuffer::Spheres => &lights.records.spheres,
            LightBuffer::Lights => &lights.records.lights,
            LightBuffer::Shapes => &lights.records.shapes,
            LightBuffer::Tiles { .. } => &lights.tiles,
        }
        .as_entire_binding();
        let entry = BindGroupEntry { binding, resource };
        binding += 1;
        entry
    })
}

/// The most lights the storage buffers that shaders bind hold under `limits`: their largest record bounds them.
fn most_lights(limits: &Limits) -> u32 {
    let largest = SPHERE_SIZE.max(LIGHT_SIZE).max(SHAPE_SIZE);
    u32::try_from(limits.max_storage_buffer_binding_size / largest).unwrap_or(u32::MAX)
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
        // A `vec4<f32>`.
        assert_eq!(SPHERE_SIZE, 16);
        // A `vec3<f32>` and an `f32`, then a `vec3<f32>` and a `u32`.
        assert_eq!(LIGHT_SIZE, 32);
        // Two `vec4<f32>`.
        assert_eq!(SHAPE_SIZE, 32);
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
                culling.max_lights <= most_lights(&Limits::default()),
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
