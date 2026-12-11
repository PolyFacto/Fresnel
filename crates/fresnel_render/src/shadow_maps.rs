//! The shadow maps (ADR 0061): the triangles of the meshes casting shadows (`mesh_casters.rs`) drawn, depth only,
//! from each light of a channel of the shadows: one map for the directional light, looking along it over the box
//! holding every caster; six for a point light, the faces of a cube around it. The shadows' march then reads them
//! (`shaders/shadow_meshes.wgsl`): a pixel is in shadow where its map saw a caster nearer the light.
//!
//! A map is drawn again only when what it shows changed: the casters, or its light (moved, turned, another light
//! in its channel). Still lights over a still level cost one read per pixel; a light moving among them (the ball's)
//! draws its six faces each frame.

use std::f32::consts::FRAC_PI_2;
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
use crate::shadow_casters::{Channel, SHADOW_CHANNELS, ShadowLight};
use crate::shadow_pass::LightKind;
use crate::shadows::ShadowQuality;

/// The passes drawing the shadow maps, timed together as one GPU zone.
const MAPS_ZONE: &str = "render.shadow_maps";
/// The shader drawing the casters into a map.
const DRAW_SHADER: &str = include_str!("shaders/shadow_map.wgsl");
/// Faces of the cube of maps around a point light: +X, -X, +Y, -Y, +Z, -Z.
const CUBE_FACES: usize = 6;
/// The maps of the point lights: a cube per channel, in one texture of layers.
const POINT_LAYERS: usize = CUBE_FACES * SHADOW_CHANNELS;
/// The views of the maps, in their buffer: the directional light's, then each point light's faces.
const VIEW_SLOTS: usize = 1 + POINT_LAYERS;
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
/// Above this cosine between the directional light and +Z, the light's map takes +Y for its up: +Z would lie along
/// the light, where it gives no up.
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
    /// World to each face of each channel's cube, in clip space: channel `c`'s face `f` at `c × 6 + f`.
    faces_from_world: [Mat4; POINT_LAYERS],
    /// Per channel, the [`LightKind`] of its map: [`LightKind::NoLight`] where none is drawn (no light, or no
    /// caster).
    kinds: UVec4,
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
}

/// A map to draw this frame: the slot of its view, and the layer it is drawn into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MapLayer {
    Sun,
    /// A face of a point light's cube: `channel × 6 + face`.
    Point(usize),
}

impl MapLayer {
    /// The slot of its view, in the views' buffer.
    fn slot(self) -> usize {
        match self {
            Self::Sun => 0,
            Self::Point(layer) => 1 + layer,
        }
    }
}

/// The maps' textures at one size.
struct MapTextures {
    sun_px: u32,
    point_px: u32,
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
    vertices: Option<CasterVertices>,
    /// What the directional light's map, then each channel's cube, shows: `None` until drawn.
    drawn: [Option<MapKey>; 1 + SHADOW_CHANNELS],
    /// The maps the next [`record`](Self::record) draws.
    pending: Vec<MapLayer>,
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
        let textures = MapTextures::new(device, &layout, &settings, &sampler, UVec2::ONE);
        Self {
            pipeline: create_pipeline(device, &views_layout),
            views,
            view_stride,
            views_group,
            layout,
            sampler,
            settings,
            textures,
            vertices: None,
            drawn: [None; 1 + SHADOW_CHANNELS],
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

    /// Prepares the maps of `channels`' lights for `casters`, at the sizes of `quality`: copies the casters to the
    /// GPU when they changed, makes the textures again when their size changes, sets the views and the settings,
    /// and lists the maps that must be drawn again.
    pub(crate) fn prepare(
        &mut self,
        device: &Device,
        queue: &Queue,
        casters: &MeshCasters,
        channels: &[Option<Channel>; SHADOW_CHANNELS],
        quality: &ShadowQuality,
    ) {
        self.pending.clear();
        self.upload(device, casters);
        let bounds = casters.bounds();
        let size = if bounds.is_some() {
            UVec2::new(quality.sun_map_px, quality.point_map_px).max(UVec2::ONE)
        } else {
            UVec2::ONE
        };
        if UVec2::new(self.textures.sun_px, self.textures.point_px) != size {
            self.textures =
                MapTextures::new(device, &self.layout, &self.settings, &self.sampler, size);
            self.drawn = [None; 1 + SHADOW_CHANNELS];
        }
        let mut settings = GpuMapSettings::zeroed();
        let Some(bounds) = bounds else {
            queue.write_buffer(&self.settings, 0, bytemuck::bytes_of(&settings));
            return;
        };
        let version = casters.version();
        let mut views = [Mat4::IDENTITY; VIEW_SLOTS];
        for (channel, light) in channels.iter().enumerate() {
            let Some(light) = light else {
                continue;
            };
            match light.light {
                ShadowLight::Sun { direction } => {
                    settings.kinds[channel] = LightKind::Sun.code();
                    settings.sun_from_world = sun_view(direction, bounds);
                    views[MapLayer::Sun.slot()] = settings.sun_from_world;
                    let key = MapKey {
                        casters: version,
                        light: direction.extend(0.0).to_array(),
                    };
                    if self.mark_drawn(0, key) {
                        self.pending.push(MapLayer::Sun);
                    }
                }
                ShadowLight::Point {
                    position, range_m, ..
                } => {
                    settings.kinds[channel] = LightKind::Point.code();
                    let key = MapKey {
                        casters: version,
                        light: position.extend(range_m).to_array(),
                    };
                    let is_new = self.mark_drawn(1 + channel, key);
                    for (face, view) in face_views(position, range_m).into_iter().enumerate() {
                        let layer = MapLayer::Point(channel * CUBE_FACES + face);
                        settings.faces_from_world[channel * CUBE_FACES + face] = view;
                        views[layer.slot()] = view;
                        if is_new {
                            self.pending.push(layer);
                        }
                    }
                }
            }
        }
        queue.write_buffer(&self.settings, 0, bytemuck::bytes_of(&settings));
        for layer in &self.pending {
            queue.write_buffer(
                &self.views,
                self.view_stride * layer.slot() as u64,
                bytemuck::bytes_of(&views[layer.slot()]),
            );
        }
    }

    /// Records into `encoder` the maps that must be drawn again, timed together by `timer`; returns their draw
    /// calls.
    pub(crate) fn record(&self, encoder: &mut CommandEncoder, timer: &mut GpuTimer) -> u32 {
        let Some(vertices) = &self.vertices else {
            return 0;
        };
        for (index, layer) in self.pending.iter().enumerate() {
            let target = match *layer {
                MapLayer::Sun => &self.textures.sun,
                MapLayer::Point(layer) => &self.textures.point_layers[layer],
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
            pass.set_pipeline(&self.pipeline);
            let offset = u32::try_from(self.view_stride * layer.slot() as u64)
                .expect("the views' buffer is a few kilobytes");
            pass.set_bind_group(0, &self.views_group, &[offset]);
            pass.set_vertex_buffer(0, vertices.buffer.slice(..));
            pass.draw(0..vertices.corners, 0..1);
        }
        u32::try_from(self.pending.len()).expect("at most a few maps a frame")
    }

    /// Frees the casters' triangles and the maps, while the shadows are off: drawn again once they are on.
    pub(crate) fn release(&mut self, device: &Device) {
        self.vertices = None;
        self.pending.clear();
        if UVec2::new(self.textures.sun_px, self.textures.point_px) != UVec2::ONE {
            self.textures = MapTextures::new(
                device,
                &self.layout,
                &self.settings,
                &self.sampler,
                UVec2::ONE,
            );
        }
        self.drawn = [None; 1 + SHADOW_CHANNELS];
    }

    /// Records that map `index` (0 the directional light's, `1 + c` channel `c`'s cube) shows `key`; returns
    /// whether it did not already, and must be drawn again.
    fn mark_drawn(&mut self, index: usize, key: MapKey) -> bool {
        let is_new = self.drawn[index] != Some(key);
        self.drawn[index] = Some(key);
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
    /// The maps at `size`: the directional light's `x` pixels a side, each face of the point lights' `y`; read by
    /// the march through `layout`, with `settings` and `sampler`.
    fn new(
        device: &Device,
        layout: &BindGroupLayout,
        settings: &Buffer,
        sampler: &Sampler,
        size: UVec2,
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
        let points = create("render.shadow_maps.points", size.y, POINT_LAYERS);
        let points_view = points.create_view(&TextureViewDescriptor {
            dimension: Some(TextureViewDimension::D2Array),
            ..TextureViewDescriptor::default()
        });
        let point_layers = (0..POINT_LAYERS as u32)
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
            sun,
            point_layers,
            group,
        }
    }
}

/// How the march declares what it reads of the maps (`shaders/shadow_meshes.wgsl`): the settings, the directional
/// light's map, the point lights' maps, the comparison sampler.
fn create_read_layout(device: &Device) -> BindGroupLayout {
    let depth = |binding, view_dimension| BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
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
                visibility: ShaderStages::FRAGMENT,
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
                visibility: ShaderStages::FRAGMENT,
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
    // Any up that is not along the light.
    let up = if direction.z.abs() < UP_ALONG_LIGHT_COS {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let view = look_to_mat4(center + direction * radius, -direction, up);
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

/// World to each face of a point light's cube at `position`, reaching `range_m`, in clip space, in the order of
/// [`FACES`].
fn face_views(position: Vec3, range_m: f32) -> [Mat4; CUBE_FACES] {
    // wgpu's clip space is DirectX's: depth from 0 to 1.
    let projection = perspective(
        FRAC_PI_2,
        1.0,
        POINT_NEAR_M,
        range_m.max(2.0 * POINT_NEAR_M),
    );
    FACES.map(|(forward, up)| projection * look_to_mat4(position, forward, up))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_uniform::assert_shader_is_valid;

    #[test]
    fn the_shader_compiles() {
        assert_shader_is_valid(DRAW_SHADER);
    }

    #[test]
    fn settings_layout_matches_the_shader() {
        // A matrix, then 24, then four `u32`.
        assert_eq!(SETTINGS_SIZE, 64 + 24 * 64 + 16);
        let shader = include_str!("shaders/shadow_meshes.wgsl");
        assert!(shader.contains(&format!("array<mat4x4<f32>, {POINT_LAYERS}>")));
        assert!(shader.contains(&format!("const CUBE_FACES: u32 = {CUBE_FACES}u;")));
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
