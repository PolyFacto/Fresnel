//! Draws the frame's decals on the G-buffer after the sprites filled it (ADR 0081): instanced boxes, one draw call per
//! run of decals sharing an atlas page; and, in their debug view, tints the pixels refusing decals.

use std::mem::size_of;

use fresnel_core::math::UVec2;
use fresnel_core::profile_set;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, BlendComponent, BlendFactor,
    BlendOperation, BlendState, BufferAddress, BufferUsages, ColorTargetState, ColorWrites,
    CommandEncoder, CompareFunction, DepthStencilState, Device, Extent3d, FragmentState,
    MultisampleState, PipelineCompilationOptions, PipelineLayoutDescriptor, PrimitiveState, Queue,
    RenderPassDescriptor, RenderPipeline, RenderPipelineDescriptor, ShaderModule,
    ShaderModuleDescriptor, ShaderSource, ShaderStages, Texture, TextureDescriptor,
    TextureDimension, TextureSampleType, TextureUsages, TextureViewDescriptor,
    TextureViewDimension, VertexBufferLayout, VertexState, VertexStepMode, vertex_attr_array,
};

use crate::decal_list::{DecalBatch, DecalInstance, DecalList};
use crate::frame_buffer::{BufferContents, FrameBuffer};
use crate::gbuffer::{
    COLOR_TARGET_COUNT, GBuffer, NORMAL_MOTION_TARGET, REFUSES_DECALS, TAKES_DECALS,
    color_target_states, decal_depth_stencil_state,
};
use crate::gpu_pages::{GpuPages, PageBinding};
use crate::gpu_timer::GpuTimer;
use crate::view_uniform::{ViewUniform, with_view};

/// The decal shader.
const SHADER: &str = with_view!(
    "shaders/octahedral.wgsl",
    "shaders/screen_triangle.wgsl",
    "shaders/decals.wgsl"
);

/// The render pass drawing the decals. Also its name in the GPU timings.
const DECAL_PASS: &str = "render.decals";
/// The render pass tinting the pixels refusing decals in their debug view. Also its name in the GPU timings.
const REFUSING_PASS: &str = "render.decals.refusing";

/// The instance buffer: it starts at the default [`DecalLimit`](crate::DecalLimit)'s decals.
const INSTANCES: BufferContents = BufferContents {
    label: "render.decals",
    items: "decals",
    initial_capacity: 256,
    group_len: 1,
    usage: BufferUsages::VERTEX,
};

/// Bytes of a decal in the instance buffer.
const INSTANCE_SIZE: BufferAddress = size_of::<DecalInstance>() as BufferAddress;

/// Vertices of a decal's box: 6 faces of two triangles (`shaders/decals.wgsl`).
const BOX_VERTICES: u32 = 36;
/// Vertices of the triangle covering the screen (`shaders/screen_triangle.wgsl`).
const SCREEN_TRIANGLE_VERTICES: u32 = 3;

/// The groups of the decal shader: the view, the decal's page, the surface.
const SURFACE_GROUP: u32 = 2;
/// Where the surface group binds the G-buffer's depth.
const DEPTH_BINDING: u32 = 0;
/// Where the surface group binds the surface's normals.
const NORMALS_BINDING: u32 = 1;

/// The decal pipelines, the GPU buffer the frame's decals are copied into, the frame's batches, and what the boxes
/// read of the surface.
pub(crate) struct DecalPass {
    /// Laying the decals' relief over the surface's, read from [`normal_copy`](Self::normal_copy).
    relief: RenderPipeline,
    /// Leaving the surface's normals as they are, read from the G-buffer's own target.
    flat: RenderPipeline,
    /// Tinting the pixels refusing decals.
    refusing: RenderPipeline,
    surface_layout: BindGroupLayout,
    instances: FrameBuffer<DecalInstance>,
    /// The frame's batches, copied from the [`DecalList`]: drawing reads no resource of the world.
    batches: Vec<DecalBatch>,
    /// Whether the frame's decals lay their relief, as the quality says.
    has_relief: bool,
    /// Whether the decals' debug view shows: the refusing pixels are tinted.
    shows_refusing: bool,
    /// The surface read by decals without relief: the G-buffer's depth and normals, bound as the G-buffer was made.
    flat_surface: Option<BindGroup>,
    /// The copy of the G-buffer's normals decals with relief read, made the first time a frame draws one, and kept
    /// at the G-buffer's size.
    normal_copy: Option<NormalCopy>,
}

/// The copy of the G-buffer's normals and motion, and the surface group reading it with the depth.
struct NormalCopy {
    texture: Texture,
    surface: BindGroup,
}

impl DecalPass {
    /// The pass drawing decals on the G-buffer, reading the camera from `view` and the decals' pages as `pages`
    /// binds them.
    pub(crate) fn new(device: &Device, view: &ViewUniform, pages: &GpuPages) -> Self {
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some(DECAL_PASS),
            source: ShaderSource::Wgsl(SHADER.into()),
        });
        let surface_layout = create_surface_layout(device);
        let groups = [view.layout(), pages.layout(), &surface_layout];
        let relief_targets = decal_targets();
        let mut flat_targets = decal_targets();
        flat_targets[NORMAL_MOTION_TARGET] = None;
        let pipeline = |label, fragment, targets: &[Option<ColorTargetState>]| {
            create_box_pipeline(device, &groups, (&shader, label, fragment), targets)
        };
        let relief = pipeline("render.decals.relief", "fragment_relief", &relief_targets);
        let flat = pipeline("render.decals.flat", "fragment_flat", &flat_targets);
        let refusing = create_refusing_pipeline(device, &shader, decal_targets()[0].clone());
        Self {
            relief,
            flat,
            refusing,
            surface_layout,
            instances: FrameBuffer::new(device, INSTANCES),
            batches: Vec::new(),
            has_relief: true,
            shows_refusing: false,
            flat_surface: None,
            normal_copy: None,
        }
    }

    /// Copies the frame's decals of `list` to the GPU and keeps their batches, to lay with their relief if
    /// `has_relief`, tinting the pixels refusing decals if `shows_refusing`, on `gbuffer`, made again if `is_resized`.
    pub(crate) fn prepare(
        &mut self,
        (device, queue): (&Device, &Queue),
        list: &DecalList,
        (has_relief, shows_refusing): (bool, bool),
        (gbuffer, is_resized): (&GBuffer, bool),
    ) {
        let count = self.instances.write(device, queue, list.instances());
        profile_set!("render.decals", u64::from(count));
        self.batches.clear();
        self.batches.extend(
            list.batches()
                .iter()
                .filter(|batch| batch.instances.start < count)
                .map(|batch| DecalBatch {
                    page: batch.page,
                    instances: batch.instances.start..batch.instances.end.min(count),
                }),
        );
        self.has_relief = has_relief;
        self.shows_refusing = shows_refusing;
        if is_resized {
            self.flat_surface = None;
            self.normal_copy = None;
        }
        if self.batches.is_empty() {
            return;
        }
        if has_relief {
            let layout = &self.surface_layout;
            self.normal_copy
                .get_or_insert_with(|| NormalCopy::new(device, layout, gbuffer));
        } else {
            let layout = &self.surface_layout;
            self.flat_surface.get_or_insert_with(|| {
                let normals = gbuffer
                    .normal_motion()
                    .create_view(&TextureViewDescriptor::default());
                create_surface(device, layout, gbuffer, &normals)
            });
        }
    }

    /// Records the frame's decals on `gbuffer` into `encoder`, reading their pages from `pages` and the camera from
    /// `view`: with relief, the copy of the normals first; then, in the decals' debug view, the tint of the pixels
    /// refusing them. Returns the draw calls.
    pub(crate) fn record(
        &self,
        (encoder, timer): (&mut CommandEncoder, &mut GpuTimer),
        (view, pages): (&ViewUniform, &GpuPages),
        gbuffer: &GBuffer,
    ) -> u32 {
        let draws = self.draw_decals((encoder, timer), (view, pages), gbuffer);
        if !self.shows_refusing {
            return draws;
        }
        let [albedo, ..] = gbuffer.kept_color_attachments();
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some(REFUSING_PASS),
            color_attachments: &[albedo],
            depth_stencil_attachment: Some(gbuffer.read_only_depth_attachment()),
            timestamp_writes: timer.pass(REFUSING_PASS),
            ..RenderPassDescriptor::default()
        });
        pass.set_pipeline(&self.refusing);
        pass.set_stencil_reference(REFUSES_DECALS);
        pass.draw(0..SCREEN_TRIANGLE_VERTICES, 0..1);
        draws + 1
    }

    /// Records the copy of the normals if the decals lay their relief, then the decals' pass; returns its draw calls.
    fn draw_decals(
        &self,
        (encoder, timer): (&mut CommandEncoder, &mut GpuTimer),
        (view, pages): (&ViewUniform, &GpuPages),
        gbuffer: &GBuffer,
    ) -> u32 {
        let (pipeline, surface) = match (self.has_relief, &self.normal_copy, &self.flat_surface) {
            (true, Some(copy), _) => (&self.relief, &copy.surface),
            (false, _, Some(surface)) => (&self.flat, surface),
            _ => return 0,
        };
        if self.batches.is_empty() {
            return 0;
        }
        if let (true, Some(copy)) = (self.has_relief, &self.normal_copy) {
            copy.record(encoder, gbuffer);
        }
        let mut attachments = gbuffer.kept_color_attachments();
        if !self.has_relief {
            attachments[NORMAL_MOTION_TARGET] = None;
        }
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some(DECAL_PASS),
            color_attachments: &attachments,
            depth_stencil_attachment: Some(gbuffer.read_only_depth_attachment()),
            timestamp_writes: timer.pass(DECAL_PASS),
            ..RenderPassDescriptor::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_stencil_reference(TAKES_DECALS);
        pass.set_bind_group(0, view.bind_group(), &[]);
        pass.set_bind_group(SURFACE_GROUP, surface, &[]);
        pass.set_vertex_buffer(0, self.instances.slice());
        let mut draw_calls = 0;
        for batch in &self.batches {
            // A page still loading shows nothing yet; one that failed shows nothing, its loading reported.
            let PageBinding::Ready(page) = pages.binding(batch.page) else {
                continue;
            };
            pass.set_bind_group(1, page, &[]);
            pass.draw(0..BOX_VERTICES, batch.instances.clone());
            draw_calls += 1;
        }
        draw_calls
    }
}

impl NormalCopy {
    /// A copy of the normals of `gbuffer`, and the surface group reading it through `layout`.
    fn new(device: &Device, layout: &BindGroupLayout, gbuffer: &GBuffer) -> Self {
        let source = gbuffer.normal_motion();
        let texture = device.create_texture(&TextureDescriptor {
            label: Some("render.decals.normals"),
            size: source.size(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: source.format(),
            usage: TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&TextureViewDescriptor::default());
        let surface = create_surface(device, layout, gbuffer, &view);
        Self { texture, surface }
    }

    /// Records the copy of the normals of `gbuffer` into `encoder`.
    fn record(&self, encoder: &mut CommandEncoder, gbuffer: &GBuffer) {
        let size: UVec2 = gbuffer.size();
        encoder.copy_texture_to_texture(
            gbuffer.normal_motion().as_image_copy(),
            self.texture.as_image_copy(),
            Extent3d {
                width: size.x,
                height: size.y,
                depth_or_array_layers: 1,
            },
        );
    }
}

/// How the decals write each target of the G-buffer: the base color and the ORM blended over the surface's by the
/// alpha the shader gives, the thickness in the ORM's alpha untouched; the normal replaced, the motion in its blue
/// and alpha untouched; the emission added.
fn decal_targets() -> [Option<ColorTargetState>; COLOR_TARGET_COUNT] {
    let added = BlendComponent {
        src_factor: BlendFactor::One,
        dst_factor: BlendFactor::One,
        operation: BlendOperation::Add,
    };
    let [albedo, normal_motion, orm, emission] = color_target_states();
    let with = |target: Option<ColorTargetState>, blend, write_mask| {
        target.map(|target| ColorTargetState {
            blend,
            write_mask,
            ..target
        })
    };
    [
        with(albedo, Some(BlendState::ALPHA_BLENDING), ColorWrites::COLOR),
        with(normal_motion, None, ColorWrites::RED | ColorWrites::GREEN),
        with(orm, Some(BlendState::ALPHA_BLENDING), ColorWrites::COLOR),
        with(
            emission,
            Some(BlendState {
                color: added,
                alpha: added,
            }),
            ColorWrites::COLOR,
        ),
    ]
}

/// How the decal shader declares the surface (group [`SURFACE_GROUP`]): the depth, which the boxes' vertices read
/// the screen's size from, and the normals.
fn create_surface_layout(device: &Device) -> BindGroupLayout {
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("render.decals.surface"),
        entries: &[
            BindGroupLayoutEntry {
                binding: DEPTH_BINDING,
                visibility: ShaderStages::VERTEX | ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Depth,
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: NORMALS_BINDING,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: false },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    })
}

/// The surface group reading the depth of `gbuffer` and `normals`.
fn create_surface(
    device: &Device,
    layout: &BindGroupLayout,
    gbuffer: &GBuffer,
    normals: &wgpu::TextureView,
) -> BindGroup {
    device.create_bind_group(&BindGroupDescriptor {
        label: Some("render.decals.surface"),
        layout,
        entries: &[
            BindGroupEntry {
                binding: DEPTH_BINDING,
                resource: BindingResource::TextureView(gbuffer.depth()),
            },
            BindGroupEntry {
                binding: NORMALS_BINDING,
                resource: BindingResource::TextureView(normals),
            },
        ],
    })
}

/// A pipeline drawing decals' boxes, with the bind groups of `groups`, the fragment entry point of `shader` given,
/// into `targets`.
fn create_box_pipeline(
    device: &Device,
    groups: &[&BindGroupLayout],
    (shader, label, fragment): (&ShaderModule, &str, &str),
    targets: &[Option<ColorTargetState>],
) -> RenderPipeline {
    let bind_group_layouts: Vec<Option<&BindGroupLayout>> =
        groups.iter().copied().map(Some).collect();
    let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &bind_group_layouts,
        immediate_size: 0,
    });
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: VertexState {
            module: shader,
            entry_point: Some("vertex_box"),
            compilation_options: PipelineCompilationOptions::default(),
            buffers: &[Some(VertexBufferLayout {
                array_stride: INSTANCE_SIZE,
                step_mode: VertexStepMode::Instance,
                attributes: &vertex_attr_array![
                    0 => Float32x3,
                    1 => Float32x3,
                    2 => Float32x3,
                    3 => Float32x3,
                    4 => Float32x2,
                    5 => Float32x2,
                    6 => Float32x4,
                    7 => Float32,
                ],
            })],
        },
        primitive: PrimitiveState::default(),
        depth_stencil: Some(decal_depth_stencil_state()),
        multisample: MultisampleState::default(),
        fragment: Some(FragmentState {
            module: shader,
            entry_point: Some(fragment),
            compilation_options: PipelineCompilationOptions::default(),
            targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// The pipeline tinting the pixels refusing decals over the whole screen, blending into the base color as
/// `albedo` says, wherever the stencil says so.
fn create_refusing_pipeline(
    device: &Device,
    shader: &ShaderModule,
    albedo: Option<ColorTargetState>,
) -> RenderPipeline {
    let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some(REFUSING_PASS),
        bind_group_layouts: &[],
        immediate_size: 0,
    });
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(REFUSING_PASS),
        layout: Some(&layout),
        vertex: VertexState {
            module: shader,
            entry_point: Some("vertex_main"),
            compilation_options: PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: PrimitiveState::default(),
        depth_stencil: Some(DepthStencilState {
            depth_compare: Some(CompareFunction::Always),
            ..decal_depth_stencil_state()
        }),
        multisample: MultisampleState::default(),
        fragment: Some(FragmentState {
            module: shader,
            entry_point: Some("fragment_refusing"),
            compilation_options: PipelineCompilationOptions::default(),
            targets: &[albedo],
        }),
        multiview_mask: None,
        cache: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_uniform::assert_shader_is_valid;

    #[test]
    fn shader_compiles() {
        assert_shader_is_valid(SHADER);
    }

    #[test]
    fn an_instance_is_eighty_bytes() {
        assert_eq!(INSTANCE_SIZE, 84);
    }
}
