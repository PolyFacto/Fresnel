//! Passes blending marks over the scene's picture from a mask a layer of sprites drew (`sprite_layer.rs`): one
//! triangle covering the screen, its fragment shader reading the mask. The outline of an editor's selection
//! (`picking.rs`), the silhouettes of what shows through what hides it (`shows_through_pass.rs`).

use fresnel_core::math::UVec2;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, BlendState, CommandEncoder, Device, LoadOp,
    Operations, RenderPassColorAttachment, RenderPassDescriptor, RenderPipeline, ShaderStages,
    StoreOp, TextureFormat, TextureSampleType, TextureView, TextureViewDimension,
};

use crate::gpu_timer::GpuTimer;
use crate::screen_pass::{FRAGMENT_MAIN, ScreenPipeline, draw_screen_triangle};

/// Where the shaders read the mask, in group 0.
const MASK_BINDING: u32 = 0;

/// What an overlay is.
#[derive(Clone, Copy, Debug)]
pub(crate) struct OverlayShape {
    /// The pass, and its name in the GPU timings.
    pub(crate) label: &'static str,
    /// The shader, after the triangle covering the screen (`shaders/screen_triangle.wgsl`): its `fragment_main`
    /// gives the color blended over the picture, alpha not premultiplied.
    pub(crate) shader: &'static str,
    /// What the mask's texels are, as the shader declares it.
    pub(crate) mask: TextureSampleType,
}

/// The part of the image an overlay draws into, in pixels from its top-left corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OverlayArea {
    /// The top-left pixel, included.
    pub(crate) min: UVec2,
    /// The bottom-right corner, excluded.
    pub(crate) max: UVec2,
}

/// An overlay's pipeline, and the mask it reads.
pub(crate) struct MaskOverlay {
    label: &'static str,
    pipeline: RenderPipeline,
    layout: BindGroupLayout,
    /// The bind group, and the mask it binds: made again when the mask is.
    bound: Option<(BindGroup, TextureView)>,
}

impl MaskOverlay {
    /// The overlay of `shape`, drawing into images of `format`.
    pub(crate) fn new(device: &Device, shape: OverlayShape, format: TextureFormat) -> Self {
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some(shape.label),
            entries: &[BindGroupLayoutEntry {
                binding: MASK_BINDING,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: shape.mask,
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let pipeline = ScreenPipeline {
            label: shape.label,
            shader: shape.shader,
            fragment: FRAGMENT_MAIN,
            bind_groups: &[&layout],
            formats: &[format],
            blend: Some(BlendState::ALPHA_BLENDING),
        }
        .create(device);
        Self {
            label: shape.label,
            pipeline,
            layout,
            bound: None,
        }
    }

    /// Records the pass blending the overlay of `mask` over `image`, over all of it or over `area` of it, where
    /// the overlay may draw (its pixels elsewhere cost nothing); returns its draw calls.
    pub(crate) fn record(
        &mut self,
        encoder: &mut CommandEncoder,
        timer: &mut GpuTimer,
        device: &Device,
        (mask, image, area): (&TextureView, &TextureView, Option<OverlayArea>),
    ) -> u32 {
        if self.bound.as_ref().is_none_or(|(_, bound)| bound != mask) {
            let group = device.create_bind_group(&BindGroupDescriptor {
                label: Some(self.label),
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
            label: Some(self.label),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: image,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                },
            })],
            timestamp_writes: timer.pass(self.label),
            ..RenderPassDescriptor::default()
        });
        if let Some(OverlayArea { min, max }) = area {
            let size = max - min;
            pass.set_scissor_rect(min.x, min.y, size.x, size.y);
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, group, &[]);
        draw_screen_triangle(&mut pass);
        1
    }
}
