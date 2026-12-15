//! Passes computing each pixel of the frame from the G-buffer or an earlier pass: one triangle covering the screen
//! (`shaders/screen_triangle.wgsl`), a fragment shader reading the textures it needs, texel by texel or through a
//! sampler.

use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, BlendState, ColorTargetState, ColorWrites,
    CommandEncoder, Device, FragmentState, LoadOp, MultisampleState, Operations,
    PipelineCompilationOptions, PrimitiveState, RenderPass, RenderPassColorAttachment,
    RenderPassDescriptor, RenderPassTimestampWrites, RenderPipeline, RenderPipelineDescriptor,
    Sampler, SamplerBindingType, ShaderStages, StoreOp, TextureFormat, TextureSampleType,
    TextureView, TextureViewDimension, VertexState,
};

use crate::pipeline::shader_and_layout;

/// Corners of the triangle covering the screen.
const SCREEN_TRIANGLE_CORNERS: u32 = 3;

/// What a screen pass's pipeline is made of.
pub(crate) struct ScreenPipeline<'a> {
    /// Its name in graphics debuggers and GPU errors.
    pub(crate) label: &'a str,
    /// The shader's source, `shaders/screen_triangle.wgsl` included: its vertex entry point is `vertex_main`.
    pub(crate) shader: &'a str,
    /// The shader's fragment entry point: [`FRAGMENT_MAIN`] unless it has several.
    pub(crate) fragment: &'a str,
    /// What the shader binds, group by group from 0.
    pub(crate) bind_groups: &'a [&'a BindGroupLayout],
    /// The formats of the images it draws into, in the order of the shader's outputs: most draw into one.
    pub(crate) formats: &'a [TextureFormat],
    /// How it blends with what was there, in every image: `None` replaces it.
    pub(crate) blend: Option<BlendState>,
}

/// The fragment entry point of a shader that has one.
pub(crate) const FRAGMENT_MAIN: &str = "fragment_main";

impl ScreenPipeline<'_> {
    /// The pipeline, on `device`.
    pub(crate) fn create(&self, device: &Device) -> RenderPipeline {
        let (shader, layout) = shader_and_layout(device, self.label, self.shader, self.bind_groups);
        let targets: Vec<Option<ColorTargetState>> = self
            .formats
            .iter()
            .map(|&format| {
                Some(ColorTargetState {
                    format,
                    blend: self.blend,
                    write_mask: ColorWrites::ALL,
                })
            })
            .collect();
        device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some(self.label),
            layout: Some(&layout),
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vertex_main"),
                compilation_options: PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: PrimitiveState::default(),
            depth_stencil: None,
            multisample: MultisampleState::default(),
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some(self.fragment),
                compilation_options: PipelineCompilationOptions::default(),
                targets: &targets,
            }),
            multiview_mask: None,
            cache: None,
        })
    }
}

/// Draws the triangle covering the screen into `pass`, with the pipeline and bind groups it has set: one draw
/// call.
pub(crate) fn draw_screen_triangle(pass: &mut RenderPass<'_>) {
    pass.draw(0..SCREEN_TRIANGLE_CORNERS, 0..1);
}

/// Begins, in `encoder`, the render pass `label` drawing every pixel of `target`, timed by `timestamp_writes`: what
/// it holds before never shows.
pub(crate) fn begin_screen_pass<'encoder>(
    encoder: &'encoder mut CommandEncoder,
    label: &str,
    target: &TextureView,
    timestamp_writes: Option<RenderPassTimestampWrites<'_>>,
) -> RenderPass<'encoder> {
    begin_pass(
        encoder,
        (label, target, timestamp_writes),
        LoadOp::Clear(wgpu::Color::BLACK),
    )
}

/// Begins, in `encoder`, the render pass `label` drawing over what `target` holds, timed by `timestamp_writes`:
/// the passes blending marks over the frame's image.
pub(crate) fn begin_overlay_pass<'encoder>(
    encoder: &'encoder mut CommandEncoder,
    label: &str,
    target: &TextureView,
    timestamp_writes: Option<RenderPassTimestampWrites<'_>>,
) -> RenderPass<'encoder> {
    begin_pass(encoder, (label, target, timestamp_writes), LoadOp::Load)
}

/// Begins, in `encoder`, the render pass `label` drawing into `target`, timed by `timestamp_writes`, starting from
/// what `load` says.
fn begin_pass<'encoder>(
    encoder: &'encoder mut CommandEncoder,
    (label, target, timestamp_writes): (&str, &TextureView, Option<RenderPassTimestampWrites<'_>>),
    load: LoadOp<wgpu::Color>,
) -> RenderPass<'encoder> {
    encoder.begin_render_pass(&RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load,
                store: StoreOp::Store,
            },
        })],
        timestamp_writes,
        ..RenderPassDescriptor::default()
    })
}

/// Where a shader reading textures through a sampler binds the sampler, in group 0: its textures follow, at the
/// bindings it chooses.
pub(crate) const SAMPLER_BINDING: u32 = 0;

/// How a screen pass's shader declares, in group 0, a filtering sampler at [`SAMPLER_BINDING`] and filterable
/// textures at `texture_bindings`.
pub(crate) fn sampled_layout(
    device: &Device,
    label: &str,
    texture_bindings: &[u32],
) -> BindGroupLayout {
    sampled_and_loaded_layout(device, label, texture_bindings, &[])
}

/// How a screen pass's shader declares, in group 0, a filtering sampler at [`SAMPLER_BINDING`], filterable textures
/// at `sampled_bindings`, and at `loaded_bindings` textures it reads texel by texel, which no sampler filters (32-bit
/// floats).
pub(crate) fn sampled_and_loaded_layout(
    device: &Device,
    label: &str,
    sampled_bindings: &[u32],
    loaded_bindings: &[u32],
) -> BindGroupLayout {
    let sampler = BindGroupLayoutEntry {
        binding: SAMPLER_BINDING,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Sampler(SamplerBindingType::Filtering),
        count: None,
    };
    let texture = |binding: &u32, filterable| BindGroupLayoutEntry {
        binding: *binding,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let sampled = sampled_bindings
        .iter()
        .map(|binding| texture(binding, true));
    let loaded = loaded_bindings
        .iter()
        .map(|binding| texture(binding, false));
    let entries: Vec<BindGroupLayoutEntry> =
        [sampler].into_iter().chain(sampled).chain(loaded).collect();
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &entries,
    })
}

/// The bind group giving `sampler` and `textures`, each at its binding, to shaders declaring `layout` (a
/// [`sampled_layout`] or a [`sampled_and_loaded_layout`]).
pub(crate) fn sampled_bind_group(
    device: &Device,
    label: &str,
    layout: &BindGroupLayout,
    sampler: &Sampler,
    textures: &[(u32, &TextureView)],
) -> BindGroup {
    let sampler = BindGroupEntry {
        binding: SAMPLER_BINDING,
        resource: BindingResource::Sampler(sampler),
    };
    let textures = textures.iter().map(|&(binding, view)| BindGroupEntry {
        binding,
        resource: BindingResource::TextureView(view),
    });
    let entries: Vec<BindGroupEntry> = [sampler].into_iter().chain(textures).collect();
    device.create_bind_group(&BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &entries,
    })
}
