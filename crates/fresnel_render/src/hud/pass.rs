//! Draws a HUD's quads over the frame, in a render pass of their own: the sprite pipeline, through a view of the
//! window's pixels, with the font's atlas sampled at the nearest pixel.

use fresnel_core::math::UVec2;
use wgpu::{
    BindGroup, BlendState, BufferUsages, ColorTargetState, ColorWrites, CommandEncoder, Device,
    FilterMode, LoadOp, Operations, Queue, RenderPassColorAttachment, RenderPassDescriptor,
    RenderPipeline, StoreOp, TextureFormat, TextureView,
};

use super::font;
use crate::frame_buffer::{BufferContents, FrameBuffer};
use crate::gpu_textures::{GpuTextures, create_sampler, upload_texture};
use crate::gpu_timer::GpuTimer;
use crate::sprite_list::SpriteInstance;
use crate::sprite_pass::{
    QUAD_CORNERS, SPRITE_SHADER, SpriteOutput, VERTEX_MAIN, create_sprite_pipeline,
};
use crate::view_uniform::{GpuView, ViewUniform};

/// Quads a pass holds room for at first: a few thousand at most (characters, and the overlay graph's bars).
const INITIAL_QUADS: usize = 4096;

/// A HUD's pipeline, view, font and quads on the GPU.
pub(crate) struct HudPass {
    /// The pass's name, in the GPU timings too.
    label: &'static str,
    pipeline: RenderPipeline,
    view: ViewUniform,
    /// The font's atlas, sampled at the nearest pixel: drawn at whole multiples of its pixels, text stays sharp.
    font: BindGroup,
    quads: FrameBuffer<SpriteInstance>,
}

impl HudPass {
    /// The pass named `label` drawing into images of `format`, with a texture bound as `textures` bind theirs.
    /// Copies the font's atlas to the GPU.
    pub(crate) fn new(
        label: &'static str,
        device: &Device,
        queue: &Queue,
        format: TextureFormat,
        textures: &GpuTextures,
    ) -> Self {
        let view = ViewUniform::new(device);
        let pipeline = create_sprite_pipeline(
            device,
            view.layout(),
            &SpriteOutput {
                label,
                shader: SPRITE_SHADER,
                vertex_entry: VERTEX_MAIN,
                fragment_entry: "fragment_blended",
                textures: textures.layout(),
                groups: &[],
                // Over the frame, alpha not premultiplied, as `Texture` takes it.
                targets: &[Some(ColorTargetState {
                    format,
                    blend: Some(BlendState::ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
                depth_stencil: None,
            },
        );
        let sampler = create_sampler(device, FilterMode::Nearest);
        let font = upload_texture(device, queue, textures.layout(), &sampler, &font::atlas());
        let quads = BufferContents {
            label,
            items: "HUD quads",
            initial_capacity: INITIAL_QUADS,
            group_len: 1,
            usage: BufferUsages::VERTEX,
        };
        Self {
            label,
            pipeline,
            view,
            font,
            quads: FrameBuffer::new(device, quads),
        }
    }

    /// Copies the frame's `quads`, in pixels of a viewport of `viewport` physical pixels, to the GPU.
    pub(crate) fn prepare(
        &mut self,
        device: &Device,
        queue: &Queue,
        viewport: UVec2,
        quads: &[SpriteInstance],
    ) {
        self.view.write(queue, &GpuView::screen(viewport));
        self.quads.write(device, queue, quads);
    }

    /// Records the pass drawing the quads [`prepare`](Self::prepare)d over `target`, timed by `timer`; returns
    /// the draw calls made.
    pub(crate) fn draw(
        &self,
        encoder: &mut CommandEncoder,
        target: &TextureView,
        timer: &mut GpuTimer,
    ) -> u32 {
        let count = self.quads.len();
        if count == 0 {
            return 0;
        }
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some(self.label),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: target,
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
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, self.view.bind_group(), &[]);
        pass.set_bind_group(1, &self.font, &[]);
        pass.set_vertex_buffer(0, self.quads.slice());
        pass.draw(0..QUAD_CORNERS, 0..count);
        1
    }
}
