//! Passes computing each pixel of the frame from the G-buffer: one triangle covering the screen
//! (`shaders/screen_triangle.wgsl`), a fragment shader reading the textures it needs, texel by texel.

use wgpu::{
    BindGroupLayout, BlendState, ColorTargetState, ColorWrites, Device, FragmentState,
    MultisampleState, PipelineCompilationOptions, PrimitiveState, RenderPass, RenderPipeline,
    RenderPipelineDescriptor, TextureFormat, VertexState,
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
    /// The format of the image it draws into.
    pub(crate) format: TextureFormat,
    /// How it blends with what was there: `None` replaces it.
    pub(crate) blend: Option<BlendState>,
}

/// The fragment entry point of a shader that has one.
pub(crate) const FRAGMENT_MAIN: &str = "fragment_main";

impl ScreenPipeline<'_> {
    /// The pipeline, on `device`.
    pub(crate) fn create(&self, device: &Device) -> RenderPipeline {
        let (shader, layout) = shader_and_layout(device, self.label, self.shader, self.bind_groups);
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
                targets: &[Some(ColorTargetState {
                    format: self.format,
                    blend: self.blend,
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
