//! The outline of the selected entities, blended over the scene's picture around the selection mask
//! (`shaders/picking_outline.wgsl`).

use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, BlendState, CommandEncoder, Device, LoadOp,
    Operations, RenderPassColorAttachment, RenderPassDescriptor, RenderPipeline, ShaderStages,
    StoreOp, TextureFormat, TextureSampleType, TextureView, TextureViewDimension,
};

use crate::gpu_timer::GpuTimer;
use crate::screen_pass::{FRAGMENT_MAIN, ScreenPipeline, draw_screen_triangle};

/// The pass, and its name in the GPU timings.
const LABEL: &str = "render.picking.outline";
/// The outline's shader, after the triangle covering the screen.
const SHADER: &str = concat!(
    include_str!("../shaders/screen_triangle.wgsl"),
    include_str!("../shaders/picking_outline.wgsl")
);
/// Where the shader reads the selection mask, in group 0.
const MASK_BINDING: u32 = 0;

/// The outline's pipeline, and the selection mask it reads.
pub(super) struct OutlinePass {
    pipeline: RenderPipeline,
    layout: BindGroupLayout,
    /// The bind group, and the mask it binds: made again when the mask is.
    bound: Option<(BindGroup, TextureView)>,
}

impl OutlinePass {
    /// The pass, drawing into images of `format`.
    pub(super) fn new(device: &Device, format: TextureFormat) -> Self {
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some(LABEL),
            entries: &[BindGroupLayoutEntry {
                binding: MASK_BINDING,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Uint,
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let pipeline = ScreenPipeline {
            label: LABEL,
            shader: SHADER,
            fragment: FRAGMENT_MAIN,
            bind_groups: &[&layout],
            formats: &[format],
            blend: Some(BlendState::ALPHA_BLENDING),
        }
        .create(device);
        Self {
            pipeline,
            layout,
            bound: None,
        }
    }

    /// Records the pass blending the outline around the selection `mask` over `image`; returns its draw calls.
    pub(super) fn record(
        &mut self,
        encoder: &mut CommandEncoder,
        timer: &mut GpuTimer,
        device: &Device,
        (mask, image): (&TextureView, &TextureView),
    ) -> u32 {
        if self.bound.as_ref().is_none_or(|(_, bound)| bound != mask) {
            let group = device.create_bind_group(&BindGroupDescriptor {
                label: Some(LABEL),
                layout: &self.layout,
                entries: &[BindGroupEntry {
                    binding: MASK_BINDING,
                    resource: BindingResource::TextureView(mask),
                }],
            });
            self.bound = Some((group, mask.clone()));
        }
        let Some((group, _)) = &self.bound else {
            return 0;
        };
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some(LABEL),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: image,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                },
            })],
            timestamp_writes: timer.pass(LABEL),
            ..RenderPassDescriptor::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, group, &[]);
        draw_screen_triangle(&mut pass);
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_uniform::assert_shader_is_valid;

    #[test]
    fn shader_compiles() {
        assert_shader_is_valid(SHADER);
    }
}
