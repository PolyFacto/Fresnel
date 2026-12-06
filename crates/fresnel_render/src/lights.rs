//! The dynamic lights of a frame: those that reach the screen, found through the spatial index,
//! laid out for the shaders, and sorted into the tiles of the screen they light.
//!
//! The target is cut into square tiles of [`LIGHT_TILE_PX`] pixels. Each point light and each
//! spot is put into the list of every tile that the sphere of its reach covers on the screen, so
//! that each pixel goes through the lights of its own tile only, in the lighting pass and in the
//! transparency pass alike (`lights.wgsl`): the cost of a pixel follows the lights that reach
//! it, not the lights of the screen. The directional lights light every pixel. The lists are
//! built on the CPU, from the screen rectangles of the spheres, which takes no compute pass, and
//! is the same on every GPU.
//!
//! The shaders light each pixel at its point in the world: they find it from its position on the
//! screen and its depth (see [`LightSpace`]), in the space of the camera, the space of the
//! normals, measured in tiles. The lights that cast shadows step a ray from each pixel towards
//! them through the depth buffer, in pixels of the target (`shadow`, in `lights.wgsl`).

use std::num::NonZero;

use bytemuck::{Pod, Zeroable};
use fresnel_ecs::World;
use fresnel_math::glam::Mat3;
use fresnel_math::{IsoProjection, ScreenPos, Vec2, Vec3, WorldPos};
use fresnel_spatial::{GroundRect, SpatialIndex};

use crate::material::world_to_camera;
use crate::pass::srgb_to_linear;
use crate::view::{View, size_to_vec2};
use crate::visible::ScreenRect;
use crate::{Light, LightKind, RenderConfig};

/// The side of the tiles of the target that the lights are sorted into, in pixels:
/// `LIGHT_TILE_PX` in `lights.wgsl`. Larger tiles make shorter lists to build, and more pixels
/// that go through a light that does not reach them.
pub(crate) const LIGHT_TILE_PX: u32 = 32;

/// The first binding of the lights in the bind group 0 of the shaders that light pixels, the
/// lighting pass and the sprites: the uniform of the frame, the lights, the tiles, then the
/// indices of their lights (`lights.wgsl`).
pub(crate) const FIRST_LIGHT_BINDING: u32 = 5;

/// The smallest gap between the cosines of the inner and the outer angles of a spot: a spot
/// whose angles are equal gets a sharp edge without dividing by zero.
const MIN_CONE_COSINE_GAP: f32 = 1.0e-4;

/// How many lights the buffer of the lights holds at first.
const INITIAL_LIGHTS: usize = 64;
/// How many indices of lights the buffer of the tiles holds at first.
const INITIAL_LIGHT_INDICES: usize = 4096;

/// The frame as the shaders that light pixels read it from its uniform buffer: `LightFrame` in
/// `lights.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct LightFrameUniform {
    /// The columns of the matrix that turns the target pixel of a point, measured from
    /// `camera_px`, and its depth, in tiles from the depth of the camera, into its position in
    /// the space of the camera, in tiles, each followed by `0.0`.
    from_pixel: [[f32; 4]; 3],
    /// The columns of the inverse of `from_pixel`, which turns a direction of the space of the
    /// camera, in tiles, into the target pixels and the depth, in tiles, it moves by, each
    /// followed by `0.0`.
    to_pixel: [[f32; 4]; 3],
    /// The target pixel of the camera, not rounded.
    camera_px: [f32; 2],
    /// How many tiles the target is cut into, across and down.
    tiles: [u32; 2],
    /// How many directional lights come first among the lights.
    directional_count: u32,
    /// Pads the structure to the size WGSL gives it, a multiple of the alignment of a matrix.
    padding: [u32; 3],
}

/// A light as the shaders read it: `Light` in `lights.wgsl`.
///
/// A point light is a spot whose cone lets every direction through: its `cone_scale` is `0.0`
/// and its `cone_offset` `1.0`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct GpuLight {
    /// The position it shines from, in the space of the camera, in tiles from the camera.
    position: [f32; 3],
    /// How far it shines, in tiles.
    reach: f32,
    /// Its linear colour times its intensity.
    color: [f32; 3],
    /// How its cone grows with the cosine of the angle between its axis and the direction of
    /// the pixel: the inverse of the gap between the cosines of its inner and outer angles.
    cone_scale: f32,
    /// The direction it shines towards, in the space of the camera, of length `1`.
    direction: [f32; 3],
    /// What its cone lets through on its axis, before the cosine grows it: minus the cosine of
    /// its outer angle, times `cone_scale`.
    cone_offset: f32,
    /// `1` if it casts shadows, `0` otherwise.
    shadows: u32,
    /// Pads the structure to the size WGSL gives it, a multiple of the alignment of a vector of
    /// 3 values.
    padding: [u32; 3],
}

/// Where the lights and the pixels of a frame are, seen from its camera.
///
/// The space of the camera is the space of the normals: `x` to the right of the screen, `y` up
/// the screen, `z` towards the camera. It is turned from the world by the angle the camera looks
/// down from (see [`world_to_camera`]), and measured in tiles, so that distances are those of the
/// world.
pub(crate) struct LightSpace {
    projection: IsoProjection,
    /// The world position of the camera.
    camera: WorldPos,
    /// Turns a direction of the world into the space of the camera.
    to_camera: Mat3,
    /// Turns the target pixel of a point, measured from the camera, and its depth, into its
    /// position in the space of the camera.
    from_pixel: Mat3,
    /// The target pixel of the camera, not rounded.
    camera_px: Vec2,
    /// Target pixels per reference pixel.
    scale: f32,
    /// How far a sphere of one tile reaches from its centre on the screen, across and down, in
    /// reference pixels.
    sphere_px: Vec2,
    /// The size of the target, in pixels.
    target_size: (u32, u32),
}

impl LightSpace {
    /// The space of a frame drawn through `view`, with the camera at `camera`, into a target of
    /// `target_size` pixels.
    pub(crate) fn new(
        projection: &IsoProjection,
        camera: WorldPos,
        view: &View,
        target_size: (u32, u32),
    ) -> Self {
        let screen_of = |axis: Vec3| projection.to_screen(WorldPos(axis)).0;
        let [x, y, z] = [Vec3::X, Vec3::Y, Vec3::Z].map(screen_of);
        // The direction along which the screen position does not change, of length `1`: the
        // depth of a position is its dot product with it.
        let towards_camera = Vec3::new(
            projection.depth(WorldPos(Vec3::X)),
            projection.depth(WorldPos(Vec3::Y)),
            projection.depth(WorldPos(Vec3::Z)),
        );
        // The point of depth `0` that projects to a screen position: a point of the ground that
        // projects there, moved along the view direction.
        let depth_zero = |screen: Vec2| {
            let ground = projection.to_world(ScreenPos(screen), 0.0).0;
            ground - towards_camera * ground.dot(towards_camera)
        };
        let from_screen = Mat3::from_cols(depth_zero(Vec2::X), depth_zero(Vec2::Y), towards_camera);
        let scale = view.scale;
        let to_camera = world_to_camera(projection);
        let per_pixel = Mat3::from_diagonal(Vec3::new(1.0 / scale, 1.0 / scale, 1.0));
        Self {
            projection: *projection,
            camera,
            to_camera,
            from_pixel: to_camera * from_screen * per_pixel,
            camera_px: Vec2::from(view.origin_px) + projection.to_screen(camera).0 * scale,
            scale,
            sphere_px: Vec2::new(
                Vec3::new(x.x, y.x, z.x).length(),
                Vec3::new(x.y, y.y, z.y).length(),
            ),
            target_size,
        }
    }

    /// The matrix that turns a direction of the space of the camera, in tiles, into the target
    /// pixels and the depth, in tiles, it moves by: the inverse of `from_pixel`.
    pub(crate) fn to_pixel(&self) -> Mat3 {
        self.from_pixel.inverse()
    }

    /// The position of `position` in the space of the camera, in tiles from the camera.
    fn camera_space(&self, position: WorldPos) -> Vec3 {
        self.to_camera * (position.0 - self.camera.0)
    }

    /// The rectangle of the target, in pixels, that a sphere of `radius` tiles around `centre`
    /// covers: its top left and its bottom right corners.
    fn sphere_on_target(&self, centre: WorldPos, radius: f32) -> (Vec2, Vec2) {
        let from_camera = WorldPos(centre.0 - self.camera.0);
        let centre_px = self.camera_px + self.projection.to_screen(from_camera).0 * self.scale;
        let half_px = self.sphere_px * (radius * self.scale);
        (centre_px - half_px, centre_px + half_px)
    }
}

/// How many tiles a target of `target_size` pixels is cut into, across and down.
fn tiles_of((width, height): (u32, u32)) -> [u32; 2] {
    [
        width.div_ceil(LIGHT_TILE_PX),
        height.div_ceil(LIGHT_TILE_PX),
    ]
}

/// The tiles a light covers, from its first to its last, included, across and down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TileRange {
    first: [u32; 2],
    last: [u32; 2],
}

impl TileRange {
    /// The tiles of a target of `target_size` pixels that the rectangle from `min` to `max`, in
    /// pixels, covers, or `None` if it is out of the target, or not a number.
    fn covering((min, max): (Vec2, Vec2), target_size: (u32, u32)) -> Option<Self> {
        let target = size_to_vec2(target_size);
        if !(min.cmplt(target).all() && max.cmpgt(Vec2::ZERO).all()) {
            return None;
        }
        let tile_px = size_to_vec2((LIGHT_TILE_PX, LIGHT_TILE_PX));
        let last = (target / tile_px).ceil() - 1.0;
        let tile = |point: Vec2| {
            let tile = (point / tile_px).floor().clamp(Vec2::ZERO, last);
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "the tile is clamped to the tiles of the target first"
            )]
            let tile = [tile.x as u32, tile.y as u32];
            tile
        };
        Some(Self {
            first: tile(min),
            last: tile(max),
        })
    }

    /// The indices of the tiles it covers, in a target cut into `columns` tiles across.
    fn indices(self, columns: u32) -> impl Iterator<Item = usize> {
        (self.first[1]..=self.last[1]).flat_map(move |row| {
            (self.first[0]..=self.last[0]).map(move |column| (row * columns + column) as usize)
        })
    }
}

/// The lists of the lights of each tile of the target, as the shaders read them.
#[derive(Debug, Default)]
struct LightTiles {
    /// For each tile, row by row, where its list starts among the indices, and how many lights
    /// it holds.
    headers: Vec<[u32; 2]>,
    /// The indices of the lights of every tile, list after list.
    indices: Vec<u32>,
}

impl LightTiles {
    /// Builds the lists of a target cut into `tiles`, where the light of index `first + i`
    /// covers `ranges[i]`.
    fn build(&mut self, tiles: [u32; 2], first: u32, ranges: &[TileRange]) {
        self.headers.clear();
        self.headers.resize((tiles[0] * tiles[1]) as usize, [0, 0]);
        // Counts the lights of each tile, then places the lists one after the other, then fills
        // them, counting again.
        for range in ranges {
            for tile in range.indices(tiles[0]) {
                self.headers[tile][1] += 1;
            }
        }
        let mut start = 0;
        for header in &mut self.headers {
            let count = header[1];
            *header = [start, 0];
            start += count;
        }
        self.indices.clear();
        self.indices.resize(start as usize, 0);
        for (light, range) in (first..).zip(ranges) {
            for tile in range.indices(tiles[0]) {
                let [start, count] = &mut self.headers[tile];
                self.indices[(*start + *count) as usize] = light;
                *count += 1;
            }
        }
    }
}

/// The lights of a frame, gathered from the world, and their tiles.
#[derive(Debug, Default)]
pub(crate) struct FrameLights {
    /// The lights, the directional ones first, as the shaders read them.
    lights: Vec<GpuLight>,
    /// The point lights and the spots, while they are gathered.
    local: Vec<GpuLight>,
    /// The tiles each of `local` covers.
    ranges: Vec<TileRange>,
    tiles: LightTiles,
    uniform: Option<LightFrameUniform>,
    /// Whether a light that reaches further than the reach of the configuration was already
    /// reported, so that it is logged once.
    warned_reach: bool,
}

impl FrameLights {
    /// Forgets the lights, for a frame without a camera, drawn into a target of `target_size`
    /// pixels.
    pub(crate) fn clear(&mut self, target_size: (u32, u32)) {
        let tiles = tiles_of(target_size);
        self.lights.clear();
        self.ranges.clear();
        self.tiles.build(tiles, 0, &[]);
        self.uniform = Some(LightFrameUniform {
            tiles,
            ..LightFrameUniform::zeroed()
        });
    }

    /// Gathers the lights of `world` that reach the screen, `shown`, seen from `space`, and
    /// sorts them into the tiles of the target.
    ///
    /// When `world` holds a [`SpatialIndex`], the point lights and the spots are those of the
    /// entities it finds near the screen, as far as [`RenderConfig::light_reach`] beyond the
    /// sprites; otherwise, every light of `world` is looked at. The directional lights are
    /// always looked at.
    pub(crate) fn gather(
        &mut self,
        world: &mut World,
        space: &LightSpace,
        shown: &ScreenRect,
        config: &RenderConfig,
    ) {
        fresnel_profile::zone!("prepare lights");
        self.lights.clear();
        self.local.clear();
        self.ranges.clear();
        let tiles = tiles_of(space.target_size);
        // The directional lights are found by a pass over every light, which also says whether
        // the index has any point light or spot to find: without one, it is not asked.
        let indexed = world.resource::<SpatialIndex>().is_some();
        let mut local = false;
        for light in world.query::<&Light>() {
            if !indexed || matches!(light.kind, LightKind::Directional { .. }) {
                self.add(space, config, light);
            } else {
                local = true;
            }
        }
        if local && let Some(index) = world.resource::<SpatialIndex>() {
            let area = shown
                .grown(config.sprite_reach)
                .ground_under(&space.projection);
            let reach = Vec2::splat(config.light_reach);
            let area = GroundRect::new(area.min - reach, area.max + reach);
            for entity in index.within(area) {
                // An entity despawned since the index was rebuilt has no light any more.
                if let Some(light) = world.get::<Light>(entity)
                    && !matches!(light.kind, LightKind::Directional { .. })
                {
                    self.add(space, config, light);
                }
            }
        }
        let directional = self.lights.len();
        self.lights.append(&mut self.local);
        let first = u32::try_from(directional).expect("far fewer lights than 2^32");
        self.tiles.build(tiles, first, &self.ranges);
        let columns = |matrix: Mat3| matrix.to_cols_array_2d().map(|[x, y, z]| [x, y, z, 0.0]);
        self.uniform = Some(LightFrameUniform {
            from_pixel: columns(space.from_pixel),
            to_pixel: columns(space.to_pixel()),
            camera_px: space.camera_px.to_array(),
            tiles,
            directional_count: first,
            padding: [0; 3],
        });
    }

    /// Adds `light` to the frame if it shines and reaches part of the target.
    fn add(&mut self, space: &LightSpace, config: &RenderConfig, light: &Light) {
        let Some(gpu) = GpuLight::new(space, light) else {
            return;
        };
        if let LightKind::Directional { .. } = light.kind {
            self.lights.push(gpu);
            return;
        }
        let ground_reach = gpu.reach + light.offset.truncate().length();
        if ground_reach > config.light_reach && !self.warned_reach {
            fresnel_log::warn!(
                "a light reaches {ground_reach} tiles from the ground under its position, \
                 further than the light reach of {}: it may go dark near the edges of the screen",
                config.light_reach,
            );
            self.warned_reach = true;
        }
        let rectangle = space.sphere_on_target(light.source(), gpu.reach);
        if let Some(range) = TileRange::covering(rectangle, space.target_size) {
            self.local.push(gpu);
            self.ranges.push(range);
        }
    }

    /// The lights of the frame, the directional ones first.
    #[cfg(test)]
    pub(crate) fn lights(&self) -> &[GpuLight] {
        &self.lights
    }
}

impl GpuLight {
    /// `light`, as the shaders read it in `space`, or `None` if it does not shine: turned off,
    /// of no reach, or with a value that is not a number.
    fn new(space: &LightSpace, light: &Light) -> Option<Self> {
        let intensity = light.intensity;
        if !(intensity > 0.0 && intensity.is_finite()) {
            return None;
        }
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a linear channel of an sRGB byte is between 0 and 1, which `f32` holds"
        )]
        let color = light
            .color
            .map(|channel| srgb_to_linear(channel) as f32 * intensity);
        let direction_of =
            |direction: Vec3| (space.to_camera * direction.normalize_or(Vec3::NEG_Z)).to_array();
        let shadows = u32::from(light.shadows);
        let (reach, direction, (cone_scale, cone_offset)) = match light.kind {
            LightKind::Point { reach } => (reach, [0.0; 3], (0.0, 1.0)),
            LightKind::Spot {
                reach,
                direction,
                inner_angle,
                outer_angle,
            } => (
                reach,
                direction_of(direction),
                cone(inner_angle, outer_angle),
            ),
            LightKind::Directional { direction } => {
                return Some(Self {
                    position: [0.0; 3],
                    reach: 0.0,
                    color,
                    cone_scale: 0.0,
                    direction: direction_of(direction),
                    cone_offset: 1.0,
                    shadows,
                    padding: [0; 3],
                });
            }
        };
        let position = space.camera_space(light.source());
        if !(reach > 0.0 && reach.is_finite() && position.is_finite()) {
            return None;
        }
        Some(Self {
            position: position.to_array(),
            reach,
            color,
            cone_scale,
            direction,
            cone_offset,
            shadows,
            padding: [0; 3],
        })
    }
}

/// The scale and the offset of the cone of a spot that shines fully up to `inner_angle` from its
/// axis, and not beyond `outer_angle`, in degrees: what it lets through is the cosine of the
/// angle of a direction from its axis, times the scale, plus the offset, kept from `0` to `1`,
/// then squared, as in glTF.
fn cone(inner_angle: f32, outer_angle: f32) -> (f32, f32) {
    let half_turn = 180.0;
    let outer = outer_angle.clamp(0.0, half_turn);
    let inner = inner_angle.clamp(0.0, outer);
    let [cos_inner, cos_outer] = [inner, outer].map(|angle| angle.to_radians().cos());
    let scale = 1.0 / (cos_inner - cos_outer).max(MIN_CONE_COSINE_GAP);
    (scale, -cos_outer * scale)
}

/// The buffers the shaders read the lights of the frame from.
pub(crate) struct LightBuffers {
    uniform: wgpu::Buffer,
    lights: StorageBuffer,
    tiles: StorageBuffer,
    indices: StorageBuffer,
}

impl LightBuffers {
    /// Empty buffers, until the first [`write`](Self::write).
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        Self {
            uniform: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("light frame"),
                size: size_of::<LightFrameUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            lights: StorageBuffer::new(device, "lights", INITIAL_LIGHTS * size_of::<GpuLight>()),
            tiles: StorageBuffer::new(device, "light tiles", size_of::<[u32; 2]>()),
            indices: StorageBuffer::new(
                device,
                "light indices",
                INITIAL_LIGHT_INDICES * size_of::<u32>(),
            ),
        }
    }

    /// Writes the lights of `frame` for the passes recorded after it, and returns whether a
    /// buffer was created again to hold them, so that the bind groups that hold the buffers are
    /// created again.
    pub(crate) fn write(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &FrameLights,
    ) -> bool {
        if let Some(uniform) = &frame.uniform {
            queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(uniform));
        }
        let lights = self
            .lights
            .write(device, queue, bytemuck::cast_slice(&frame.lights));
        let tiles = self
            .tiles
            .write(device, queue, bytemuck::cast_slice(&frame.tiles.headers));
        let indices = self
            .indices
            .write(device, queue, bytemuck::cast_slice(&frame.tiles.indices));
        lights || tiles || indices
    }

    /// The entries of the buffers in the layout of a bind group, from [`FIRST_LIGHT_BINDING`],
    /// read by the fragment shaders.
    pub(crate) fn layout_entries() -> [wgpu::BindGroupLayoutEntry; 4] {
        let entry = |offset: u32, ty| wgpu::BindGroupLayoutEntry {
            binding: FIRST_LIGHT_BINDING + offset,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let storage = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        [
            entry(
                0,
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: NonZero::new(size_of::<LightFrameUniform>() as u64),
                },
            ),
            entry(1, storage),
            entry(2, storage),
            entry(3, storage),
        ]
    }

    /// The entries of the buffers in a bind group, from [`FIRST_LIGHT_BINDING`].
    pub(crate) fn entries(&self) -> [wgpu::BindGroupEntry<'_>; 4] {
        let buffers = [
            &self.uniform,
            &self.lights.buffer,
            &self.tiles.buffer,
            &self.indices.buffer,
        ];
        let mut binding = FIRST_LIGHT_BINDING;
        buffers.map(|buffer| {
            let entry = wgpu::BindGroupEntry {
                binding,
                resource: buffer.as_entire_binding(),
            };
            binding += 1;
            entry
        })
    }
}

/// A storage buffer written once per frame, which grows to the next power of two of its size
/// when a frame writes more.
struct StorageBuffer {
    label: &'static str,
    buffer: wgpu::Buffer,
}

impl StorageBuffer {
    /// A buffer labelled `label`, of `size` bytes, rounded up to the alignment of the copies.
    fn new(device: &wgpu::Device, label: &'static str, size: usize) -> Self {
        Self {
            label,
            buffer: Self::create(device, label, size),
        }
    }

    /// Writes `bytes` at the start of the buffer, created again larger first if it cannot hold
    /// them, and returns whether it was.
    fn write(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8]) -> bool {
        let grown = bytes.len() as u64 > self.buffer.size();
        if grown {
            self.buffer = Self::create(device, self.label, bytes.len().next_power_of_two());
        }
        if !bytes.is_empty() {
            queue.write_buffer(&self.buffer, 0, bytes);
        }
        grown
    }

    fn create(device: &wgpu::Device, label: &str, size: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: (size as u64).next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use fresnel_ecs::Entity;
    use fresnel_spatial::{Position, SpatialConfig};

    use super::*;
    use crate::material::world_up;

    /// The screen of the tests, the default reference resolution.
    const TARGET: (u32, u32) = (1920, 1080);

    fn projection() -> IsoProjection {
        IsoProjection::new(Vec2::new(128.0, 64.0), 64.0)
    }

    /// The space of a frame of `TARGET` pixels, on a screen twice the reference resolution so
    /// that the scale shows, with the camera at `camera`.
    fn space(camera: WorldPos) -> (LightSpace, ScreenRect) {
        let projection = projection();
        let view = View::new(TARGET, (960, 540), projection.to_screen(camera));
        (
            LightSpace::new(&projection, camera, &view, TARGET),
            ScreenRect::shown(&view, TARGET),
        )
    }

    /// Points spread over a few tiles around the origin, at several heights.
    fn points() -> impl Iterator<Item = Vec3> {
        (0..125u8).map(|i| {
            let [x, y, z] = [i % 5, i / 5 % 5, i / 25].map(|v| f32::from(v) * 1.7 - 3.4);
            Vec3::new(x, y, z * 0.5)
        })
    }

    #[test]
    fn a_pixel_and_its_depth_give_back_its_point() {
        let camera = WorldPos::new(10.0, -4.0, 1.0);
        let (space, _) = space(camera);
        let projection = projection();
        for offset in points() {
            let point = WorldPos(camera.0 + offset);
            let pixel = space.camera_px + projection.to_screen(WorldPos(offset)).0 * space.scale;
            let depth = projection.depth(point) - projection.depth(camera);
            let found = space.from_pixel * (pixel - space.camera_px).extend(depth);
            let expected = space.camera_space(point);
            assert!(
                (found - expected).length() < 1e-4,
                "{offset}: {found} {expected}"
            );
        }
    }

    #[test]
    fn a_direction_moves_its_point_by_the_pixels_and_the_depth_it_gives() {
        let camera = WorldPos::new(10.0, -4.0, 1.0);
        let (space, _) = space(camera);
        let projection = projection();
        let to_pixel = space.to_pixel();
        let start = Vec3::new(0.5, -1.0, 0.25);
        let pixel_of = |offset: Vec3| projection.to_screen(WorldPos(offset)).0 * space.scale;
        for offset in points() {
            let moved = space.camera_space(WorldPos(camera.0 + start + offset))
                - space.camera_space(WorldPos(camera.0 + start));
            let found = to_pixel * moved;
            let expected = (pixel_of(start + offset) - pixel_of(start))
                .extend(projection.depth(WorldPos(offset)));
            assert!(
                (found - expected).length() < 1e-3,
                "{offset}: {found} {expected}"
            );
        }
    }

    #[test]
    fn the_rectangle_of_a_sphere_holds_every_point_of_it() {
        let camera = WorldPos::new(3.0, 2.0, 0.0);
        let (space, _) = space(camera);
        let projection = projection();
        let centre = WorldPos::new(4.0, 1.0, 1.5);
        let radius = 2.0;
        let (min, max) = space.sphere_on_target(centre, radius);
        for direction in points().filter(|point| *point != Vec3::ZERO) {
            let point = centre.0 - camera.0 + direction.normalize() * radius;
            let pixel = space.camera_px + projection.to_screen(WorldPos(point)).0 * space.scale;
            assert!(
                pixel.cmpge(min - 1e-3).all() && pixel.cmple(max + 1e-3).all(),
                "{pixel} out of {min} {max}"
            );
        }
        // The rectangle touches the sphere: its sides are reached along the axes of the screen.
        let along_x = Vec3::new(1.0, -1.0, 0.0).normalize() * radius;
        let edge = space.camera_px
            + projection
                .to_screen(WorldPos(centre.0 - camera.0 + along_x))
                .0
                * space.scale;
        assert!((edge.x - max.x).abs() < 1e-2, "{edge} {max}");
    }

    #[test]
    fn a_rectangle_covers_the_tiles_under_it_inside_the_target() {
        let tile = |x: f32, y: f32| Vec2::new(x, y) * 32.0;
        let covering = |min, max| TileRange::covering((min, max), TARGET);
        assert_eq!(
            covering(tile(1.5, 2.0), tile(3.2, 2.5)),
            Some(TileRange {
                first: [1, 2],
                last: [3, 2],
            })
        );
        // Clamped to the 60×34 tiles of the target.
        assert_eq!(
            covering(tile(-5.0, -5.0), tile(100.0, 100.0)),
            Some(TileRange {
                first: [0, 0],
                last: [59, 33],
            })
        );
        for (min, max) in [
            (tile(-3.0, 1.0), tile(0.0, 2.0)),
            (tile(1.0, 34.0), tile(2.0, 40.0)),
            (tile(f32::NAN, 1.0), tile(2.0, 2.0)),
        ] {
            assert_eq!(covering(min, max), None, "{min} {max}");
        }
    }

    #[test]
    fn each_tile_lists_the_lights_that_cover_it() {
        let tiles = [7, 5];
        let ranges = [
            TileRange {
                first: [0, 0],
                last: [6, 4],
            },
            TileRange {
                first: [2, 1],
                last: [3, 3],
            },
            TileRange {
                first: [3, 3],
                last: [6, 4],
            },
        ];
        let mut lists = LightTiles::default();
        let first = 2;
        lists.build(tiles, first, &ranges);
        for row in 0..tiles[1] {
            for column in 0..tiles[0] {
                let [start, count] = lists.headers[(row * tiles[0] + column) as usize];
                let listed = &lists.indices[start as usize..(start + count) as usize];
                let expected: Vec<u32> = (first..)
                    .zip(ranges)
                    .filter(|(_, range)| {
                        (range.first[0]..=range.last[0]).contains(&column)
                            && (range.first[1]..=range.last[1]).contains(&row)
                    })
                    .map(|(light, _)| light)
                    .collect();
                assert_eq!(listed, expected, "tile ({column}, {row})");
            }
        }
        assert_eq!(lists.indices.len(), 35 + 6 + 8);
    }

    /// The lights of `world` gathered for a camera at `camera`, from the point lights and the
    /// spots of reach `reach` it holds: their positions in the world.
    fn gathered(world: &mut World, camera: WorldPos) -> FrameLights {
        let (space, shown) = space(camera);
        let mut lights = FrameLights::default();
        lights.gather(world, &space, &shown, &RenderConfig::new(projection()));
        lights
    }

    /// Spawns `light`, with a `Position` at its position if `positioned`.
    fn spawn(world: &mut World, light: Light, positioned: bool) -> Entity {
        if positioned {
            world.spawn((Position::new(light.position), light))
        } else {
            world.spawn(light)
        }
    }

    fn index(world: &mut World) {
        let positions: Vec<_> = world
            .query::<(Entity, &Position)>()
            .map(|(entity, position)| (entity, position.current))
            .collect();
        let mut index = SpatialIndex::new(SpatialConfig::default());
        index.rebuild(positions);
        world.insert_resource(index);
    }

    #[test]
    fn the_lights_that_reach_the_screen_are_found_through_the_index() {
        let camera = WorldPos::ZERO;
        let (space, shown) = space(camera);
        // The screen shows a diamond of the ground about 15 tiles wide around the camera: a
        // light 20 tiles away along `x` is out of it, below the bottom right corner.
        let out_of_screen = WorldPos::new(20.0, 0.0, 0.0);
        let on_screen = projection().to_screen(out_of_screen).0;
        assert!(!shown.overlaps_box(on_screen, on_screen));
        let near = Light::point([255; 3], 1.0, 12.0).with_position(out_of_screen);
        let short = Light::point([255; 3], 1.0, 2.0).with_position(out_of_screen);
        let far = Light::point([255; 3], 1.0, 12.0).with_position(WorldPos::new(200.0, 0.0, 0.0));
        let sun = Light::directional([255; 3], 1.0, Vec3::new(1.0, 0.0, -1.0));
        let unplaced = Light::point([255; 3], 1.0, 4.0);
        let off = Light::point([255; 3], 0.0, 4.0);

        let mut world = World::new();
        for (light, positioned) in [
            (near, true),
            (short, true),
            (far, true),
            (sun, false),
            (unplaced, false),
            (off, true),
        ] {
            spawn(&mut world, light, positioned);
        }
        let expected_near = GpuLight::new(&space, &near).unwrap();
        let expected_sun = GpuLight::new(&space, &sun).unwrap();
        let expected_unplaced = GpuLight::new(&space, &unplaced).unwrap();

        // Without an index, every light is looked at: the light without a position too.
        let scanned = gathered(&mut world, camera);
        assert_eq!(
            scanned.lights(),
            [expected_sun, expected_near, expected_unplaced]
        );
        assert_eq!(scanned.uniform.unwrap().directional_count, 1);

        // Through the index, only the lights of the entities that have a position, and the
        // directional lights.
        index(&mut world);
        let indexed = gathered(&mut world, camera);
        assert_eq!(indexed.lights(), [expected_sun, expected_near]);
        // The light in reach covers the tiles of the bottom right corner of the target.
        let uniform = indexed.uniform.unwrap();
        assert_eq!(uniform.tiles, [60, 34]);
        let last_tile = indexed.tiles.headers.last().unwrap();
        assert_eq!(indexed.tiles.indices[last_tile[0] as usize..][..1], [1]);
        assert_eq!(indexed.tiles.headers[0][1], 0);
    }

    #[test]
    fn lights_are_laid_out_in_the_space_of_the_camera() {
        let camera = WorldPos::new(5.0, 5.0, 0.0);
        let (space, _) = space(camera);
        let light = Light::spot(
            [255, 0, 128],
            2.0,
            6.0,
            Vec3::new(0.0, 0.0, -3.0),
            10.0,
            30.0,
        )
        .with_position(WorldPos::new(6.0, 5.0, 0.0))
        .with_offset(Vec3::new(0.0, 0.0, 1.0));
        let gpu = GpuLight::new(&space, &light).unwrap();
        let expected = space.to_camera * Vec3::new(1.0, 0.0, 1.0);
        assert!((Vec3::from(gpu.position) - expected).length() < 1e-6);
        assert_eq!(gpu.reach, 6.0);
        assert_eq!(gpu.color[..2], [2.0, 0.0]);
        assert!((f64::from(gpu.color[2]) - 2.0 * srgb_to_linear(128)).abs() < 1e-6);
        let down = -world_up(&projection());
        assert!((Vec3::from(gpu.direction) - down).length() < 1e-6);
        // The cone lets everything through up to 10 degrees from its axis, nothing from 30.
        let through = |angle: f32| {
            let cosine = angle.to_radians().cos();
            (cosine * gpu.cone_scale + gpu.cone_offset).clamp(0.0, 1.0)
        };
        assert_eq!(through(5.0), 1.0);
        assert!((through(10.0) - 1.0).abs() < 1e-5);
        assert!(through(20.0) > 0.0 && through(20.0) < 1.0);
        assert!(through(30.0).abs() < 1e-5);
        assert_eq!(through(40.0), 0.0);
        // It casts shadows, unless it is set not to.
        assert_eq!(gpu.shadows, 1);
        let unshadowed = GpuLight::new(&space, &light.with_shadows(false)).unwrap();
        assert_eq!(unshadowed.shadows, 0);
        assert_eq!(
            GpuLight {
                shadows: 1,
                ..unshadowed
            },
            gpu
        );
    }

    #[test]
    fn lights_that_do_not_shine_are_left_out() {
        let (space, _) = space(WorldPos::ZERO);
        for light in [
            Light::point([255; 3], 0.0, 4.0),
            Light::point([255; 3], -1.0, 4.0),
            Light::point([255; 3], f32::NAN, 4.0),
            Light::point([255; 3], 1.0, 0.0),
            Light::point([255; 3], 1.0, f32::INFINITY),
            Light::point([255; 3], 1.0, 4.0).with_position(WorldPos::new(f32::NAN, 0.0, 0.0)),
        ] {
            assert_eq!(GpuLight::new(&space, &light), None, "{light:?}");
        }
    }

    #[test]
    fn a_spot_of_equal_angles_has_a_sharp_edge() {
        let (scale, offset) = cone(30.0, 30.0);
        assert!(scale.is_finite() && offset.is_finite());
        let cosine = 30.0_f32.to_radians().cos();
        assert!(((cosine + 0.01) * scale + offset) >= 1.0);
        assert!(((cosine - 0.01) * scale + offset) <= 0.0);
        // An inner angle wider than the outer one is the outer one.
        assert_eq!(cone(50.0, 30.0), (scale, offset));
    }

    #[test]
    fn a_frame_without_a_camera_has_no_light() {
        let mut lights = FrameLights::default();
        lights.clear((100, 40));
        assert_eq!(lights.lights(), []);
        assert_eq!(lights.uniform.unwrap().tiles, [4, 2]);
        assert_eq!(lights.tiles.headers, [[0, 0]; 8]);
    }

    #[test]
    fn the_frame_matches_the_layout_of_the_shader() {
        assert_eq!(size_of::<LightFrameUniform>(), 128);
        assert_eq!(size_of::<GpuLight>(), 64);
    }
}
