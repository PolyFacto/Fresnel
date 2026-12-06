//! The HDR target the sprites are drawn into, and the tonemapping that brings it back to the
//! range of the screen.
//!
//! The target holds linear colours in half floats, which keep the values above `1.0` that the
//! lights will add up to. The tonemapping is the Khronos PBR Neutral tonemapper, made to show
//! the colours of the textures as they are: the colours whose brightest channel is below
//! `0.76` are kept, and the brighter ones are compressed towards `1.0`, keeping their hue.
//!
//! Its toe is left out: it removes `0.04` from every colour, the reflection that the PBR
//! lighting adds to every surface, which the sprites do not have until the lighting comes. With
//! it, the dark colours of the images would be drawn much darker.

/// The format of the HDR target: linear colours in half floats, which every GPU draws, blends
/// and samples.
pub(crate) const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// The vertices of the triangle that covers the whole output.
const TRIANGLE_VERTICES: u32 = 3;
/// The label of the pass of the tonemapping and of its pipeline.
const LABEL: &str = "tonemap";

/// Tonemaps the HDR target, which the passes before it draw into, to the output.
pub(crate) struct TonemapPass {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    source: HdrTarget,
}

impl TonemapPass {
    /// The tonemapping into outputs of `output_format`, which should be an sRGB format.
    pub(crate) fn new(device: &wgpu::Device, output_format: wgpu::TextureFormat) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(LABEL),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    // Read one texel per pixel, without filtering.
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let shader = device.create_shader_module(wgpu::include_wgsl!("tonemap.wgsl"));
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(LABEL),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(LABEL),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: output_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let source = HdrTarget::new(device, &layout, (1, 1));
        Self {
            layout,
            pipeline,
            source,
        }
    }

    /// Creates the HDR target again if the output is no longer `size` pixels.
    pub(crate) fn fit(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        if size != self.source.size {
            self.source = HdrTarget::new(device, &self.layout, size);
        }
    }

    /// The HDR target, which the passes before the tonemapping draw into.
    pub(crate) fn source(&self) -> &wgpu::TextureView {
        &self.source.view
    }

    /// Records the tonemapping of the HDR target into `output`, which it covers whole.
    pub(crate) fn encode(&self, encoder: &mut wgpu::CommandEncoder, output: &wgpu::TextureView) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(LABEL),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    // Every pixel is written: what the output held is not read.
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..wgpu::RenderPassDescriptor::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.source.bind_group, &[]);
        pass.draw(0..TRIANGLE_VERTICES, 0..1);
    }
}

/// The HDR target, as large as the output, and the bind group that gives it to the tonemapping.
struct HdrTarget {
    /// Its size, in pixels.
    size: (u32, u32),
    view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
}

impl HdrTarget {
    /// An HDR target of `size` pixels, read through bind groups of `layout`.
    fn new(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        (width, height): (u32, u32),
    ) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("hdr target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hdr target"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });
        Self {
            size: (width, height),
            view,
            bind_group,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shader_is_valid_wgsl() {
        crate::test_support::assert_valid_wgsl(include_str!("tonemap.wgsl"));
    }
}
