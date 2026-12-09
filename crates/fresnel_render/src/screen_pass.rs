//! Passes computing each pixel of the frame from the G-buffer: one triangle covering the screen
//! (`shaders/screen_triangle.wgsl`), a fragment shader reading the textures it needs, texel by texel.

use wgpu::{
    BindGroupLayout, ColorTargetState, ColorWrites, Device, FragmentState, MultisampleState,
    PipelineCompilationOptions, PipelineLayoutDescriptor, PrimitiveState, RenderPass,
    RenderPipeline, RenderPipelineDescriptor, ShaderModuleDescriptor, ShaderSource, TextureFormat,
    VertexState,
};

/// Corners of the triangle covering the screen.
const SCREEN_TRIANGLE_CORNERS: u32 = 3;

/// What a screen pass's pipeline is made of.
pub(crate) struct ScreenPipeline<'a> {
    /// Its name in graphics debuggers and GPU errors.
    pub(crate) label: &'a str,
    /// The shader's source, `shaders/screen_triangle.wgsl` included: its entry points are `vertex_main` and
    /// `fragment_main`.
    pub(crate) shader: &'a str,
    /// What the shader binds, group by group from 0.
    pub(crate) bind_groups: &'a [&'a BindGroupLayout],
    /// The format of the image it draws into, replacing what was there.
    pub(crate) format: TextureFormat,
}

impl ScreenPipeline<'_> {
    /// The pipeline, on `device`.
    pub(crate) fn create(&self, device: &Device) -> RenderPipeline {
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some(self.label),
            source: ShaderSource::Wgsl(self.shader.into()),
        });
        let bind_group_layouts: Vec<Option<&BindGroupLayout>> =
            self.bind_groups.iter().copied().map(Some).collect();
        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some(self.label),
            bind_group_layouts: &bind_group_layouts,
            immediate_size: 0,
        });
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
                entry_point: Some("fragment_main"),
                compilation_options: PipelineCompilationOptions::default(),
                targets: &[Some(ColorTargetState {
                    format: self.format,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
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
