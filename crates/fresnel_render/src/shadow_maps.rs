//! The shadow maps (ADR 0061, ADR 0079, ADR 0083): the triangles of the meshes casting shadows (`mesh_casters.rs`)
//! drawn, depth only, from each light holding a slot of the shadows: one map for the directional light, looking along
//! it over the box holding every caster; six for a point light, the faces of a cube around it; one for a spot light,
//! a frustum over its cone, unless its cone is too wide for one; an area light's cube from its center, and a wide
//! spot's, leaving blank the faces behind the way it shines. The shadows' march and the volumetric fog then read them
//! (`shaders/shadow_meshes.wgsl`): a pixel is in shadow where its map saw a caster nearer the light.
//!
//! The point lights' maps share one texture of layers, a run of them per slot ([`MapLayers`]), which grows with the
//! lights casting shadows in view: 4 bytes a texel, a cube of 512 texels a side 6 MB.
//!
//! A map is drawn again only when what it shows changed: the casters, or its light (moved, turned, another light
//! in its slot). Still lights over a still level cost one read per pixel; a light moving among them (the ball's)
//! draws its six faces each frame, a spot its one.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_3};
use std::mem::size_of;
use std::num::NonZeroU64;

use bytemuck::{Pod, Zeroable};
use fresnel_core::math::camera::rh::proj::directx::{orthographic, perspective};
use fresnel_core::math::camera::rh::view::look_to_mat4;
use fresnel_core::math::{Mat4, UVec2, UVec4, Vec3};
use wgpu::util::{BufferInitDescriptor, DeviceExt};
use wgpu::{
    AddressMode, BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout,
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingResource, BindingType, Buffer,
    BufferAddress, BufferBinding, BufferBindingType, BufferDescriptor, BufferUsages,
    CommandEncoder, CompareFunction, DepthBiasState, DepthStencilState, Device, FilterMode, LoadOp,
    MultisampleState, Operations, PipelineCompilationOptions, PrimitiveState, Queue,
    RenderPassDepthStencilAttachment, RenderPassDescriptor, RenderPipeline,
    RenderPipelineDescriptor, Sampler, SamplerBindingType, SamplerDescriptor, ShaderStages,
    StencilState, StoreOp, TextureDescriptor, TextureDimension, TextureSampleType, TextureUsages,
    TextureView, TextureViewDescriptor, TextureViewDimension, VertexAttribute, VertexBufferLayout,
    VertexFormat, VertexState, VertexStepMode,
};

use crate::gbuffer::{DEPTH_FORMAT, FAR_DEPTH};
use crate::gpu_timer::GpuTimer;
use crate::mesh_casters::{Bounds, MeshCasters};
use crate::pipeline::shader_and_layout;
use crate::shadow_pass::LightKind;
use crate::shadow_slots::{MAX_SHADOW_SLOTS, ShadowLight, Slot};
use crate::shadows::ShadowQuality;

/// The passes drawing the shadow maps, timed together as one GPU zone.
const MAPS_ZONE: &str = "render.shadow_maps";
/// The shader drawing the casters into a map.
const DRAW_SHADER: &str = include_str!("shaders/shadow_map.wgsl");
/// Faces of the cube of maps around a point light: +X, -X, +Y, -Y, +Z, -Z.
const CUBE_FACES: usize = 6;
/// The most layers of the point lights' maps: a cube per slot.
const MAX_POINT_LAYERS: usize = CUBE_FACES * MAX_SHADOW_SLOTS;
/// The views of the maps, in their buffer: the directional light's, then each slot's faces.
const VIEW_SLOTS: usize = 1 + MAX_POINT_LAYERS;
/// Where each face of the cube looks from the light, and which way is up in it: any, so long as the march reads
/// the faces as they were drawn, through the same views.
const FACES: [(Vec3, Vec3); CUBE_FACES] = [
    (Vec3::X, Vec3::Z),
    (Vec3::NEG_X, Vec3::Z),
    (Vec3::Y, Vec3::Z),
    (Vec3::NEG_Y, Vec3::Z),
    (Vec3::Z, Vec3::Y),
    (Vec3::NEG_Z, Vec3::Y),
];
/// Meters from a point light its maps start: what stands nearer casts nothing. Below the ball's radius, which holds
/// its light.
const POINT_NEAR_M: f32 = 0.01;
/// The widest cone, radians across, a spot casts through one frustum (ADR 0079): wider, the frustum's texels
/// stretch far towards its edges, and it casts through a cube.
const MAX_FRUSTUM_ANGLE: f32 = 2.0 * FRAC_PI_3;
/// The narrowest frustum, radians across: a spot of a narrower cone (lighting next to nothing) is drawn through
/// this, a perspective needing an angle. A degree.
const MIN_FRUSTUM_ANGLE: f32 = 1.0_f32.to_radians();
/// The cosine from the way a light shines up to which a face of its cube counts as behind it, left blank: its
/// corners lie at most this little in front of the light's plane. Not 0: an aim rounded from its angles leaves a
/// face lying along the plane a hair in front of it; a light's area sends a thousandth of its strongest there.
const GRAZING_COS: f32 = 1.0e-3;
/// Above this cosine between the way a map looks and +Z, the map takes +Y for its up: +Z would lie along the way
/// it looks, where it gives no up.
const UP_ALONG_LIGHT_COS: f32 = 0.99;
/// Meters of room the directional light's map leaves around the casters, so that their edges are not cut by
/// rounding.
const SUN_MARGIN_M: f32 = 0.1;
/// How far each caster is drawn away from the light, in its slope across a texel of the map: twice its depth's
/// change across a texel. A surface reads its own depth in the map a little nearer the light than it stands, by as
/// much as the texel it falls in slopes: without it, lit surfaces shadow themselves in stripes.
const SLOPE_BIAS: f32 = 2.0;
/// Bytes of a corner in the vertex buffer: three `f32`.
const CORNER_BYTES: BufferAddress = size_of::<Vec3>() as BufferAddress;
/// Bytes of a view, world to the map's clip space.
const VIEW_BYTES: u64 = size_of::<Mat4>() as u64;

/// The maps' settings as the march reads them (`MeshShadows` in `shaders/shadow_meshes.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct GpuMapSettings {
    /// World to the directional light's map, in clip space.
    sun_from_world: Mat4,
    /// World to each face of each slot's cube, in clip space; a frustum's in the first.
    faces_from_world: [[Mat4; CUBE_FACES]; MAX_SHADOW_SLOTS],
    /// Per slot: in `x`, the [`MapKind`] of its maps, where none is drawn (no light, or no caster) 0, the settings'
    /// start: [`LightKind::NoLight`]; in `y`, the first layer of its maps in the point lights' texture.
    maps: [UVec4; MAX_SHADOW_SLOTS],
}

/// What a slot's maps are, as the march reads them (`SUN`, `POINT`, `FRUSTUM` in `shaders/shadow_meshes.wgsl`,
/// the first two [`LightKind`]'s codes).
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MapKind {
    Sun = LightKind::Sun as u32,
    /// A cube of six faces around the light.
    Cube = LightKind::Point as u32,
    /// One frustum, in one layer.
    Frustum = LightKind::Point as u32 + 1,
}

impl MapKind {
    /// The kind as the settings hold it.
    fn code(self) -> u32 {
        self as u32
    }
}

/// The maps a light at a point casts its shadows through (ADR 0079).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PointMaps {
    /// The six faces of a cube around it. With `front`, the way it shines (a unit vector), the faces wholly behind
    /// the plane through it facing `front`, where it lights nothing, are left blank: an area light's, a wide
    /// spot's.
    Cube { front: Option<Vec3> },
    /// One frustum along `axis`, a unit vector, holding the cone whose half angle has `cos_half_angle` for
    /// cosine: a spot's, drawn into one layer.
    Frustum { axis: Vec3, cos_half_angle: f32 },
}

impl PointMaps {
    /// A spot's, shining along `axis` in the cone whose half angle has `cos_half_angle` for cosine: one frustum,
    /// or a cube for a cone wider than [`MAX_FRUSTUM_ANGLE`].
    pub(crate) fn spot(axis: Vec3, cos_half_angle: f32) -> Self {
        if cos_half_angle >= (0.5 * MAX_FRUSTUM_ANGLE).cos() {
            Self::Frustum {
                axis,
                cos_half_angle,
            }
        } else {
            Self::Cube { front: Some(axis) }
        }
    }

    /// The layers of the point lights' texture its maps take.
    fn layers(self) -> usize {
        match self {
            Self::Cube { .. } => CUBE_FACES,
            Self::Frustum { .. } => 1,
        }
    }
}

/// Bytes of the settings in their buffer.
const SETTINGS_SIZE: u64 = size_of::<GpuMapSettings>() as u64;

/// What a map shows, which draws it again when it changes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct MapKey {
    /// The casters' version ([`MeshCasters::version`]).
    casters: u64,
    /// Towards the directional light, or a point light's position then its range in `w`.
    light: [f32; 4],
    /// A point light's maps.
    maps: Option<PointMaps>,
}

/// A map to draw this frame: where its view lies in the views' buffer, and the texture and layer it is drawn into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MapLayer {
    Sun,
    /// Face `face` of the maps of slot `slot`, drawn into `layer` of the point lights' texture.
    Point {
        slot: usize,
        face: usize,
        layer: usize,
    },
}

impl MapLayer {
    /// The slot of its view, in the views' buffer.
    fn view(self) -> usize {
        match self {
            Self::Sun => 0,
            Self::Point { slot, face, .. } => 1 + slot * CUBE_FACES + face,
        }
    }
}

/// A map to draw this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PendingMap {
    layer: MapLayer,
    /// Whether it is left blank, cleared without its casters: a face of a cube behind the way its light shines.
    blank: bool,
}

/// A map of a point light: its view, world to its clip space, and whether it is left blank.
#[derive(Clone, Copy, Debug, PartialEq)]
struct LayerMap {
    view: Mat4,
    blank: bool,
}

/// Where each slot's maps lie among the layers of the point lights' texture: a run of layers each, a cube's six or
/// a frustum's one, kept while its light needs as many, so that its maps are not drawn again. The texture grows when
/// the runs no longer fit, up to a cube for every slot.
#[derive(Debug, Default)]
struct MapLayers {
    /// Per slot, its first layer and how many it holds.
    runs: [Option<(usize, usize)>; MAX_SHADOW_SLOTS],
    /// Layers of the texture.
    capacity: usize,
}

impl MapLayers {
    /// Gives each slot `needs[slot]` layers, keeping the runs of those holding as many already, freeing the others.
    /// Returns whether every run was laid out again, packed from the first layer and the texture grown if they do
    /// not fit: their maps must all be drawn again.
    fn place(&mut self, needs: &[usize; MAX_SHADOW_SLOTS]) -> bool {
        for (run, &need) in self.runs.iter_mut().zip(needs) {
            if run.is_some_and(|(_, count)| count != need) {
                *run = None;
            }
        }
        for (slot, &need) in needs.iter().enumerate() {
            if need == 0 || self.runs[slot].is_some() {
                continue;
            }
            let Some(first) = self.free_run(need) else {
                self.pack(needs);
                return true;
            };
            self.runs[slot] = Some((first, need));
        }
        false
    }

    /// The first layer of `need` free ones in a row, if the texture has them.
    fn free_run(&self, need: usize) -> Option<usize> {
        let mut first = 0;
        while first + need <= self.capacity {
            let overlapping = self
                .runs
                .iter()
                .flatten()
                .find(|&&(start, count)| start < first + need && first < start + count);
            match overlapping {
                Some(&(start, count)) => first = start + count,
                None => return Some(first),
            }
        }
        None
    }

    /// Lays every slot's `needs` out from the first layer, in the slots' order, the texture growing to hold them:
    /// to twice its layers at least, so that lights coming into view one by one do not grow it each time.
    fn pack(&mut self, needs: &[usize; MAX_SHADOW_SLOTS]) {
        let mut first = 0;
        for (run, &need) in self.runs.iter_mut().zip(needs) {
            *run = (need > 0).then_some((first, need));
            first += need;
        }
        if first > self.capacity {
            self.capacity = first.max(2 * self.capacity).min(MAX_POINT_LAYERS);
        }
    }

    /// The first layer of `slot`'s run, if it has one.
    fn first(&self, slot: usize) -> Option<usize> {
        self.runs[slot].map(|(first, _)| first)
    }
}

/// The maps' textures at one size.
struct MapTextures {
    sun_px: u32,
    point_px: u32,
    /// Layers of the point lights' maps.
    point_layer_count: usize,
    sun: TextureView,
    /// Each layer of the point lights' maps, to draw into.
    point_layers: Vec<TextureView>,
    /// What the march reads: the settings, every map, the sampler.
    group: BindGroup,
}

/// The casters' triangles on the GPU.
struct CasterVertices {
    buffer: Buffer,
    corners: u32,
    version: u64,
}

/// The shadow maps, their pipeline, and what the march reads them through.
pub(crate) struct ShadowMaps {
    pipeline: RenderPipeline,
    /// The view of each map, a slot each, `view_stride` bytes apart.
    views: Buffer,
    view_stride: u64,
    views_group: BindGroup,
    /// How the march declares what it reads of the maps (`shaders/shadow_meshes.wgsl`).
    layout: BindGroupLayout,
    sampler: Sampler,
    settings: Buffer,
    textures: MapTextures,
    /// Where each slot's point maps lie in [`textures`](Self::textures).
    layers: MapLayers,
    vertices: Option<CasterVertices>,
    /// What each slot's maps show: `None` until drawn.
    drawn: [Option<MapKey>; MAX_SHADOW_SLOTS],
    /// The maps the next [`record`](Self::record) draws.
    pending: Vec<PendingMap>,
}

impl ShadowMaps {
    pub(crate) fn new(device: &Device) -> Self {
        let view_stride = u64::from(device.limits().min_uniform_buffer_offset_alignment)
            .max(VIEW_BYTES)
            .next_multiple_of(VIEW_BYTES);
        let views = device.create_buffer(&BufferDescriptor {
            label: Some(MAPS_ZONE),
            size: view_stride * VIEW_SLOTS as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let views_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some(MAPS_ZONE),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(VIEW_BYTES),
                },
                count: None,
            }],
        });
        let views_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some(MAPS_ZONE),
            layout: &views_layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer: &views,
                    offset: 0,
                    size: NonZeroU64::new(VIEW_BYTES),
                }),
            }],
        });
        let layout = create_read_layout(device);
        let sampler = device.create_sampler(&SamplerDescriptor {
            label: Some(MAPS_ZONE),
            address_mode_u: AddressMode::ClampToEdge,
            address_mode_v: AddressMode::ClampToEdge,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            // A pixel is lit where its depth lies at or before what the map saw: the four nearest texels' answers,
            // blended (2 × 2 percentage-closer filtering).
            compare: Some(CompareFunction::LessEqual),
            ..SamplerDescriptor::default()
        });
        let settings = device.create_buffer(&BufferDescriptor {
            label: Some(MAPS_ZONE),
            size: SETTINGS_SIZE,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let textures = MapTextures::new(device, &layout, (&settings, &sampler), UVec2::ONE, 0);
        Self {
            pipeline: create_pipeline(device, &views_layout),
            views,
            view_stride,
            views_group,
            layout,
            sampler,
            settings,
            textures,
            layers: MapLayers::default(),
            vertices: None,
            drawn: [None; MAX_SHADOW_SLOTS],
            pending: Vec::with_capacity(VIEW_SLOTS),
        }
    }

    /// How the march declares what it reads of the maps.
    pub(crate) fn layout(&self) -> &BindGroupLayout {
        &self.layout
    }

    /// What the march reads of the maps.
    pub(crate) fn group(&self) -> &BindGroup {
        &self.textures.group
    }

    /// Prepares the maps of `slots`' lights for `casters`, at the sizes of `quality`: copies the casters to the GPU
    /// when they changed, places each slot's maps among the layers, makes the textures again when their size or
    /// their layers change, sets the views and the settings, and lists the maps that must be drawn again.
    pub(crate) fn prepare(
        &mut self,
        device: &Device,
        queue: &Queue,
        casters: &MeshCasters,
        slots: &[Option<Slot>; MAX_SHADOW_SLOTS],
        quality: &ShadowQuality,
    ) {
        self.pending.clear();
        self.upload(device, casters);
        let mut settings = GpuMapSettings::zeroed();
        let Some(bounds) = casters.bounds() else {
            queue.write_buffer(&self.settings, 0, bytemuck::bytes_of(&settings));
            return;
        };
        let needs = slots.map(|slot| match slot.map(|slot| slot.light) {
            Some(ShadowLight::Point { maps, .. }) => maps.layers(),
            Some(ShadowLight::Sun { .. }) | None => 0,
        });
        if self.layers.place(&needs) {
            self.drawn = [None; MAX_SHADOW_SLOTS];
        }
        let size = UVec2::new(quality.sun_map_px, quality.point_map_px).max(UVec2::ONE);
        if UVec2::new(self.textures.sun_px, self.textures.point_px) != size
            || self.textures.point_layer_count != self.layers.capacity
        {
            self.textures = MapTextures::new(
                device,
                &self.layout,
                (&self.settings, &self.sampler),
                size,
                self.layers.capacity,
            );
            self.drawn = [None; MAX_SHADOW_SLOTS];
        }
        let version = casters.version();
        let mut views = [Mat4::IDENTITY; VIEW_SLOTS];
        for (slot, held) in slots.iter().enumerate() {
            let Some(held) = held else {
                self.drawn[slot] = None;
                continue;
            };
            match held.light {
                ShadowLight::Sun { direction, .. } => {
                    settings.maps[slot].x = MapKind::Sun.code();
                    settings.sun_from_world = sun_view(direction, bounds);
                    views[MapLayer::Sun.view()] = settings.sun_from_world;
                    let key = MapKey {
                        casters: version,
                        light: direction.extend(0.0).to_array(),
                        maps: None,
                    };
                    if self.mark_drawn(slot, key) {
                        self.pending.push(PendingMap {
                            layer: MapLayer::Sun,
                            blank: false,
                        });
                    }
                }
                ShadowLight::Point {
                    position,
                    range_m,
                    maps,
                    ..
                } => {
                    let key = MapKey {
                        casters: version,
                        light: position.extend(range_m).to_array(),
                        maps: Some(maps),
                    };
                    let is_new = self.mark_drawn(slot, key);
                    let first = self.layers.first(slot).expect("placed above");
                    let (kind, faces) = point_views(position, range_m, maps);
                    let first_code = u32::try_from(first).expect("a few hundred layers");
                    settings.maps[slot] = UVec4::new(kind.code(), first_code, 0, 0);
                    for (face, map) in faces.into_iter().enumerate() {
                        let Some(map) = map else {
                            continue;
                        };
                        let layer = MapLayer::Point {
                            slot,
                            face,
                            layer: first + face,
                        };
                        settings.faces_from_world[slot][face] = map.view;
                        views[layer.view()] = map.view;
                        if is_new {
                            self.pending.push(PendingMap {
                                layer,
                                blank: map.blank,
                            });
                        }
                    }
                }
            }
        }
        queue.write_buffer(&self.settings, 0, bytemuck::bytes_of(&settings));
        for map in self.pending.iter().filter(|map| !map.blank) {
            let view = map.layer.view();
            queue.write_buffer(
                &self.views,
                self.view_stride * view as u64,
                bytemuck::bytes_of(&views[view]),
            );
        }
    }

    /// Records into `encoder` the maps that must be drawn again, the blank ones cleared, timed together by
    /// `timer`; returns their draw calls.
    pub(crate) fn record(&self, encoder: &mut CommandEncoder, timer: &mut GpuTimer) -> u32 {
        let Some(vertices) = &self.vertices else {
            return 0;
        };
        let mut draws = 0_u32;
        for (index, map) in self.pending.iter().enumerate() {
            let target = match map.layer {
                MapLayer::Sun => &self.textures.sun,
                MapLayer::Point { layer, .. } => &self.textures.point_layers[layer],
            };
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some(MAPS_ZONE),
                color_attachments: &[],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: target,
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(FAR_DEPTH),
                        store: StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: timer.span_pass(MAPS_ZONE, index, self.pending.len()),
                ..RenderPassDescriptor::default()
            });
            if map.blank {
                continue;
            }
            pass.set_pipeline(&self.pipeline);
            let offset = u32::try_from(self.view_stride * map.layer.view() as u64)
                .expect("the views' buffer is some tens of kilobytes");
            pass.set_bind_group(0, &self.views_group, &[offset]);
            pass.set_vertex_buffer(0, vertices.buffer.slice(..));
            pass.draw(0..vertices.corners, 0..1);
            draws += 1;
        }
        draws
    }

    /// Frees the casters' triangles and the maps, while the shadows are off: drawn again once they are on.
    pub(crate) fn release(&mut self, device: &Device) {
        self.vertices = None;
        self.pending.clear();
        self.layers = MapLayers::default();
        if UVec2::new(self.textures.sun_px, self.textures.point_px) != UVec2::ONE
            || self.textures.point_layer_count != 0
        {
            self.textures = MapTextures::new(
                device,
                &self.layout,
                (&self.settings, &self.sampler),
                UVec2::ONE,
                0,
            );
        }
        self.drawn = [None; MAX_SHADOW_SLOTS];
    }

    /// Records that the maps of `slot` show `key`; returns whether they did not already, and must be drawn again.
    fn mark_drawn(&mut self, slot: usize, key: MapKey) -> bool {
        let is_new = self.drawn[slot] != Some(key);
        self.drawn[slot] = Some(key);
        is_new
    }

    /// Copies the casters' triangles to the GPU when they changed since the last copy.
    fn upload(&mut self, device: &Device, casters: &MeshCasters) {
        if self
            .vertices
            .as_ref()
            .is_some_and(|vertices| vertices.version == casters.version())
        {
            return;
        }
        let corners = casters.corners();
        self.vertices = (!corners.is_empty()).then(|| CasterVertices {
            buffer: device.create_buffer_init(&BufferInitDescriptor {
                label: Some(MAPS_ZONE),
                contents: bytemuck::cast_slice(corners),
                usage: BufferUsages::VERTEX,
            }),
            corners: u32::try_from(corners.len()).expect("fewer than 2^32 corners"),
            version: casters.version(),
        });
    }
}

impl MapTextures {
    /// The maps at `size`: the directional light's `x` pixels a side, each face of the point lights' `y`, of which
    /// there are `point_layer_count` (one at least, a texture holding a layer at least); read by the march through
    /// `layout`, with `settings` and `sampler`.
    fn new(
        device: &Device,
        layout: &BindGroupLayout,
        (settings, sampler): (&Buffer, &Sampler),
        size: UVec2,
        point_layer_count: usize,
    ) -> Self {
        let create = |label: &str, side: u32, layers: usize| {
            device.create_texture(&TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: side,
                    height: side,
                    depth_or_array_layers: u32::try_from(layers).expect("a few layers"),
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let sun = create("render.shadow_maps.sun", size.x, 1)
            .create_view(&TextureViewDescriptor::default());
        let points = create(
            "render.shadow_maps.points",
            size.y,
            point_layer_count.max(1),
        );
        let points_view = points.create_view(&TextureViewDescriptor {
            dimension: Some(TextureViewDimension::D2Array),
            ..TextureViewDescriptor::default()
        });
        let point_layers = (0..u32::try_from(point_layer_count).expect("a few hundred layers"))
            .map(|layer| {
                points.create_view(&TextureViewDescriptor {
                    dimension: Some(TextureViewDimension::D2),
                    base_array_layer: layer,
                    array_layer_count: Some(1),
                    ..TextureViewDescriptor::default()
                })
            })
            .collect();
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: Some(MAPS_ZONE),
            layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: settings.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&sun),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::TextureView(&points_view),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::Sampler(sampler),
                },
            ],
        });
        Self {
            sun_px: size.x,
            point_px: size.y,
            point_layer_count,
            sun,
            point_layers,
            group,
        }
    }
}

/// How the march and the volumetric fog declare what they read of the maps (`shaders/shadow_meshes.wgsl`): the
/// settings, the directional light's map, the point lights' maps, the comparison sampler.
fn create_read_layout(device: &Device) -> BindGroupLayout {
    // The march reads them, and the volumetric fog.
    let visibility = ShaderStages::FRAGMENT | ShaderStages::COMPUTE;
    let depth = |binding, view_dimension| BindGroupLayoutEntry {
        binding,
        visibility,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Depth,
            view_dimension,
            multisampled: false,
        },
        count: None,
    };
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some(MAPS_ZONE),
        entries: &[
            BindGroupLayoutEntry {
                binding: 0,
                visibility,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(SETTINGS_SIZE),
                },
                count: None,
            },
            depth(1, TextureViewDimension::D2),
            depth(2, TextureViewDimension::D2Array),
            BindGroupLayoutEntry {
                binding: 3,
                visibility,
                ty: BindingType::Sampler(SamplerBindingType::Comparison),
                count: None,
            },
        ],
    })
}

/// The pipeline drawing the casters' depth into a map, both sides of each triangle, through the view of
/// `views_layout`.
fn create_pipeline(device: &Device, views_layout: &BindGroupLayout) -> RenderPipeline {
    let (shader, layout) = shader_and_layout(device, MAPS_ZONE, DRAW_SHADER, &[views_layout]);
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(MAPS_ZONE),
        layout: Some(&layout),
        vertex: VertexState {
            module: &shader,
            entry_point: Some("vertex_main"),
            compilation_options: PipelineCompilationOptions::default(),
            buffers: &[Some(VertexBufferLayout {
                array_stride: CORNER_BYTES,
                step_mode: VertexStepMode::Vertex,
                attributes: &[VertexAttribute {
                    format: VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0,
                }],
            })],
        },
        // Both sides: a model's faces need not turn outward (ADR 0056).
        primitive: PrimitiveState::default(),
        depth_stencil: Some(DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(CompareFunction::Less),
            stencil: StencilState::default(),
            bias: DepthBiasState {
                constant: 0,
                slope_scale: SLOPE_BIAS,
                clamp: 0.0,
            },
        }),
        multisample: MultisampleState::default(),
        fragment: None,
        multiview_mask: None,
        cache: None,
    })
}

/// World to the directional light's map, in clip space: looking along the light, `direction` (towards the light,
/// a unit vector), over the box `bounds` with some room, its depths from 0 nearest the light to 1 farthest.
fn sun_view(direction: Vec3, bounds: Bounds) -> Mat4 {
    let center = (bounds.min + bounds.max) * 0.5;
    let radius = (bounds.max - bounds.min).length() * 0.5 + SUN_MARGIN_M;
    let view = look_to_mat4(
        center + direction * radius,
        -direction,
        up_across(direction),
    );
    // The box's corners seen from the light: what the map must hold across.
    let (mut low, mut high) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for corner in 0..8_u32 {
        let pick = |bit: u32, min: f32, max: f32| if corner & bit == 0 { min } else { max };
        let point = Vec3::new(
            pick(1, bounds.min.x, bounds.max.x),
            pick(2, bounds.min.y, bounds.max.y),
            pick(4, bounds.min.z, bounds.max.z),
        );
        let seen = view.transform_point3(point);
        low = low.min(seen);
        high = high.max(seen);
    }
    let room = Vec3::splat(SUN_MARGIN_M);
    let (low, high) = (low - room, high + room);
    // Seen from the light, the box lies before it, within twice the radius.
    orthographic(low.x, high.x, low.y, high.y, 0.0, 2.0 * radius) * view
}

/// An up for a map looking along `forward`, a unit vector: +Z, or +Y where +Z lies along it.
fn up_across(forward: Vec3) -> Vec3 {
    if forward.z.abs() < UP_ALONG_LIGHT_COS {
        Vec3::Z
    } else {
        Vec3::Y
    }
}

/// The maps of a light at `position`, reaching `range_m`, cast through `maps`: their kind, and by face of its
/// channel's cube, its view and whether it is left blank; a frustum's in the first face, the others unused.
fn point_views(
    position: Vec3,
    range_m: f32,
    maps: PointMaps,
) -> (MapKind, [Option<LayerMap>; CUBE_FACES]) {
    match maps {
        PointMaps::Cube { front } => {
            let views = face_views(position, range_m);
            let layers = std::array::from_fn(|face| {
                Some(LayerMap {
                    view: views[face],
                    blank: front.is_some_and(|front| is_behind(FACES[face], front)),
                })
            });
            (MapKind::Cube, layers)
        }
        PointMaps::Frustum {
            axis,
            cos_half_angle,
        } => {
            let mut layers = [None; CUBE_FACES];
            layers[0] = Some(LayerMap {
                view: frustum_view(position, range_m, axis, cos_half_angle),
                blank: false,
            });
            (MapKind::Frustum, layers)
        }
    }
}

/// A perspective from a point light's position, `angle` radians across a square, reaching `range_m`.
fn point_projection(angle: f32, range_m: f32) -> Mat4 {
    // wgpu's clip space is DirectX's: depth from 0 to 1.
    perspective(angle, 1.0, POINT_NEAR_M, range_m.max(2.0 * POINT_NEAR_M))
}

/// World to each face of a point light's cube at `position`, reaching `range_m`, in clip space, in the order of
/// [`FACES`].
fn face_views(position: Vec3, range_m: f32) -> [Mat4; CUBE_FACES] {
    let projection = point_projection(FRAC_PI_2, range_m);
    FACES.map(|(forward, up)| projection * look_to_mat4(position, forward, up))
}

/// World to a spot's map at `position`, reaching `range_m`, in clip space: a frustum along `axis`, a unit vector,
/// holding the cone whose half angle has `cos_half_angle` for cosine, the circle of its edge within the square.
fn frustum_view(position: Vec3, range_m: f32, axis: Vec3, cos_half_angle: f32) -> Mat4 {
    let angle = (2.0 * cos_half_angle.clamp(-1.0, 1.0).acos()).max(MIN_FRUSTUM_ANGLE);
    point_projection(angle, range_m) * look_to_mat4(position, axis, up_across(axis))
}

/// Whether the face of a cube looking along `forward`, `up` its up, lies wholly behind the plane through the
/// cube's center facing `front`, a unit vector: each of its corners [`GRAZING_COS`] at most in front of it.
fn is_behind((forward, up): (Vec3, Vec3), front: Vec3) -> bool {
    let right = forward.cross(up);
    [-1.0, 1.0].into_iter().all(|across| {
        [-1.0, 1.0].into_iter().all(|along| {
            let corner = (forward + right * across + up * along).normalize();
            corner.dot(front) <= GRAZING_COS
        })
    })
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_4, PI};

    use super::*;
    use crate::color::Color;
    use crate::light::{AreaLight, SpotLight};
    use crate::light_list::LightEntry;
    use crate::view_uniform::assert_shader_is_valid;

    #[test]
    fn the_shader_compiles() {
        assert_shader_is_valid(DRAW_SHADER);
    }

    #[test]
    fn settings_layout_matches_the_shader() {
        // A matrix, then six per slot, then four `u32` per slot.
        let slots = MAX_SHADOW_SLOTS as u64;
        assert_eq!(
            SETTINGS_SIZE,
            64 + slots * CUBE_FACES as u64 * 64 + slots * 16
        );
        let shader = include_str!("shaders/shadow_meshes.wgsl");
        let faces = format!("array<array<mat4x4<f32>, {CUBE_FACES}>, {MAX_SHADOW_SLOTS}>");
        assert!(shader.contains(&faces));
        assert!(shader.contains(&format!("array<vec4<u32>, {MAX_SHADOW_SLOTS}>")));
        assert!(shader.contains(&format!("const CUBE_FACES: u32 = {CUBE_FACES}u;")));
        let frustum = MapKind::Frustum.code();
        assert!(shader.contains(&format!("const FRUSTUM: u32 = {frustum}u;")));
    }

    /// `needs` for the first slots, none for the others.
    fn needs(first: &[usize]) -> [usize; MAX_SHADOW_SLOTS] {
        std::array::from_fn(|slot| first.get(slot).copied().unwrap_or(0))
    }

    #[test]
    fn slots_keep_their_layers_while_others_come_and_go() {
        let mut layers = MapLayers::default();
        assert!(
            layers.place(&needs(&[6, 1, 6])),
            "the first lights grow the texture"
        );
        assert_eq!(layers.capacity, 13);
        assert_eq!(
            [0, 1, 2].map(|slot| layers.first(slot)),
            [Some(0), Some(6), Some(7)]
        );
        // The spot goes; a cube takes slot 3: no room left, all laid out again in a texture twice as large.
        assert!(layers.place(&needs(&[6, 0, 6, 6])));
        assert_eq!(layers.capacity, 26);
        assert_eq!(
            [0, 2, 3].map(|slot| layers.first(slot)),
            [Some(0), Some(6), Some(12)]
        );
        // Another spot fits in the room left: the others keep theirs.
        assert!(!layers.place(&needs(&[6, 1, 6, 6])));
        assert_eq!(layers.first(1), Some(18));
        assert_eq!(layers.first(3), Some(12));
        // The first cube goes, a spot taking its slot: it fits where the cube was.
        assert!(!layers.place(&needs(&[1, 1, 6, 6])));
        assert_eq!(layers.first(0), Some(0));
    }

    #[test]
    fn every_slot_may_hold_a_cube() {
        let mut layers = MapLayers::default();
        let mut growing = needs(&[]);
        for slot in 0..MAX_SHADOW_SLOTS {
            growing[slot] = CUBE_FACES;
            layers.place(&growing);
        }
        assert!(layers.capacity <= MAX_POINT_LAYERS);
        let mut runs: Vec<(usize, usize)> = layers.runs.iter().flatten().copied().collect();
        runs.sort_unstable();
        assert_eq!(runs.len(), MAX_SHADOW_SLOTS);
        for pair in runs.windows(2) {
            assert!(pair[0].0 + pair[0].1 <= pair[1].0, "{pair:?} overlap");
        }
        assert!(
            runs.last()
                .is_some_and(|(first, count)| first + count <= layers.capacity)
        );
    }

    /// Where `point` falls in the map of `view`: its texture coordinates, and its depth.
    fn in_map(view: Mat4, point: Vec3) -> Vec3 {
        let clip = view.project_point3(point);
        Vec3::new(clip.x * 0.5 + 0.5, 0.5 - clip.y * 0.5, clip.z)
    }

    #[test]
    fn the_sun_s_map_holds_every_caster_nearer_the_light_first() {
        let bounds = Bounds {
            min: Vec3::new(-2.0, -1.0, 0.0),
            max: Vec3::new(3.0, 4.0, 1.0),
        };
        // From above, a little to the east.
        let direction = Vec3::new(0.3, 0.0, 1.0).normalize();
        let view = sun_view(direction, bounds);
        for corner in [bounds.min, bounds.max, Vec3::new(3.0, -1.0, 0.0)] {
            let seen = in_map(view, corner);
            assert!(
                seen.cmpge(Vec3::ZERO).all() && seen.cmple(Vec3::ONE).all(),
                "{corner}: {seen}"
            );
        }
        let top = in_map(view, Vec3::new(0.0, 0.0, 1.0));
        let bottom = in_map(view, Vec3::ZERO);
        assert!(top.z < bottom.z, "nearer the light, nearer 0");
    }

    /// The faces of a light's cube left blank, of the maps it casts through as `entry`.
    fn blank_faces(entry: &LightEntry) -> Vec<usize> {
        let (maps, range_m) = entry.shadow_maps();
        let (kind, layers) = point_views(Vec3::ZERO, range_m, maps);
        assert_eq!(kind, MapKind::Cube);
        (0..CUBE_FACES)
            .filter(|&face| layers[face].expect("every face").blank)
            .collect()
    }

    #[test]
    fn a_spot_s_frustum_holds_its_cone() {
        let light = Vec3::new(1.0, 2.0, 3.0);
        // 50° across, aimed down and to the east, as the light test's.
        let spot = SpotLight::new(Color::WHITE, 1_000.0, 6.0)
            .with_cone(50.0_f32.to_radians(), 0.2)
            .aimed(FRAC_PI_2, -FRAC_PI_4);
        let entry = LightEntry::spot(1, &spot, light);
        let (maps, range_m) = entry.shadow_maps();
        assert_eq!(range_m, 6.0);
        let (kind, layers) = point_views(light, range_m, maps);
        assert_eq!(kind, MapKind::Frustum);
        assert!(layers[1..].iter().all(Option::is_none), "one map");
        let view = layers[0].expect("its map").view;
        let axis = spot.aim();
        let center = in_map(view, light + axis * 2.0);
        assert!(
            center.abs_diff_eq(Vec3::new(0.5, 0.5, center.z), 1e-5),
            "{center}"
        );
        // Around its edge, 25° from the axis: within the map.
        let across = axis.cross(Vec3::Z).normalize();
        let up = across.cross(axis);
        for step in 0..16 {
            let turn = PI * step as f32 / 8.0;
            let side = across * turn.cos() + up * turn.sin();
            let edge_angle = 25.0_f32.to_radians();
            let edge = light + (axis * edge_angle.cos() + side * edge_angle.sin()) * 3.0;
            let seen = in_map(view, edge);
            assert!(
                seen.cmpge(Vec3::splat(-1e-4)).all() && seen.cmple(Vec3::splat(1.0 + 1e-4)).all(),
                "{step}: {seen}"
            );
        }
    }

    #[test]
    fn wide_spots_cast_through_a_cube_blank_behind_them() {
        let spot = |angle_deg: f32| {
            let light =
                SpotLight::new(Color::WHITE, 1_000.0, 6.0).with_cone(angle_deg.to_radians(), 0.15);
            LightEntry::spot(1, &light, Vec3::ZERO).shadow_maps().0
        };
        assert!(matches!(spot(120.0), PointMaps::Frustum { .. }));
        assert!(matches!(spot(10.0), PointMaps::Frustum { .. }));
        let wide =
            SpotLight::new(Color::WHITE, 1_000.0, 6.0).with_cone(150.0_f32.to_radians(), 0.15);
        // Straight down: the face looking up is left blank.
        assert_eq!(blank_faces(&LightEntry::spot(1, &wide, Vec3::ZERO)), [4]);
        assert!(matches!(spot(180.0), PointMaps::Cube { front: Some(_) }));
    }

    #[test]
    fn a_point_light_draws_its_six_faces() {
        let maps = PointMaps::Cube { front: None };
        let (kind, layers) = point_views(Vec3::ZERO, 4.0, maps);
        assert_eq!(kind, MapKind::Cube);
        assert!(layers.iter().all(|map| map.is_some_and(|map| !map.blank)));
    }

    #[test]
    fn an_area_light_leaves_blank_the_faces_behind_its_lit_side() {
        let panel = |aim_heading: f32, aim_elevation: f32| {
            let light = AreaLight::new(Color::WHITE, 1_000.0, 5.0, 1.2, 0.6)
                .aimed(aim_heading, aim_elevation);
            LightEntry::area(1, &light, Vec3::ZERO)
        };
        // Facing down: +Z. Facing +X along the horizon: -X. Facing between +X and +Y: -X and -Y.
        assert_eq!(blank_faces(&panel(0.0, -FRAC_PI_2)), [4]);
        assert_eq!(blank_faces(&panel(FRAC_PI_2, 0.0)), [1]);
        assert_eq!(blank_faces(&panel(FRAC_PI_4, 0.0)), [1, 3]);
        // Tilted 45° down towards +X: -X and +Z, each with an edge along its plane.
        assert_eq!(blank_faces(&panel(FRAC_PI_2, -FRAC_PI_4)), [1, 4]);
    }

    #[test]
    fn an_area_light_s_maps_reach_its_range_from_its_edge() {
        let light = AreaLight::new(Color::WHITE, 1_000.0, 5.0, 1.2, 0.5);
        let (_, range_m) = LightEntry::area(1, &light, Vec3::ZERO).shadow_maps();
        assert!((range_m - 5.65).abs() < 1e-5, "{range_m}");
    }

    #[test]
    fn each_face_of_a_point_light_s_cube_sees_its_side() {
        let light = Vec3::new(1.0, 2.0, 0.5);
        let views = face_views(light, 4.0);
        for (face, (forward, _)) in FACES.iter().enumerate() {
            let seen = in_map(views[face], light + *forward);
            assert!(
                seen.abs_diff_eq(Vec3::new(0.5, 0.5, seen.z), 1.0e-5),
                "{face}: {seen}"
            );
            assert!(seen.z > 0.0 && seen.z < 1.0, "{face}: {seen}");
            let farther = in_map(views[face], light + *forward * 2.0);
            assert!(farther.z > seen.z, "{face}");
        }
    }
}
