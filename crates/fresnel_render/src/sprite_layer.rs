//! Layers of the frame's sprites: the sprites drawn again into an image of their own, by a shader of their own,
//! which reads a group of its own after the view and the textures (group 2). The picking's id layer and selection
//! mask (`picking.rs`), the mask of what shows through (`shows_through_pass.rs`).

use fresnel_core::math::UVec2;
use wgpu::{
    BindGroup, Color, ColorTargetState, CommandEncoder, Device, LoadOp, Operations,
    RenderPassColorAttachment, RenderPassDepthStencilAttachment, RenderPassDescriptor, StoreOp,
    TextureFormat, TextureUsages, TextureView,
};

use crate::gbuffer::{DEPTH_FORMAT, FAR_DEPTH, depth_stencil_state};
use crate::gpu_pages::GpuPages;
use crate::gpu_textures::GpuTextures;
use crate::gpu_timer::GpuTimer;
use crate::render_target::RenderTarget;
use crate::sprite_pass::{FrameSprites, SpriteEntry, SpritePipelines, SpritePipelinesShape};
use crate::view_uniform::ViewUniform;

/// Where a layer's shader reads its own group: after the view and the textures.
const LAYER_GROUP: u32 = 2;

/// What a layer is.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LayerShape {
    /// The pass, its pipelines and its image: its name in graphics debuggers and the GPU timings.
    pub(crate) label: &'static str,
    /// Its shader: the sprites' (`SPRITE_SHADER`), followed by its own entry points.
    pub(crate) shader: &'static str,
    /// The vertex entry point.
    pub(crate) vertex: &'static str,
    /// The fragment entry points of plain sprites, then packed ones.
    pub(crate) fragments: (&'static str, &'static str),
    pub(crate) format: TextureFormat,
    /// The name of its depth buffer, if the nearest sprite wins each pixel; without one, every sprite drawn does.
    pub(crate) depth: Option<&'static str>,
    /// What the image is used for besides being drawn into and read.
    pub(crate) usage: TextureUsages,
}

/// A layer's pipelines and images, at the size of the scene it is drawn for.
pub(crate) struct SpriteLayer {
    shape: LayerShape,
    pipelines: SpritePipelines,
    targets: Option<Targets>,
}

/// A layer's image and depth buffer, at one size.
struct Targets {
    image: TextureView,
    depth: Option<TextureView>,
    size: UVec2,
}

impl SpriteLayer {
    /// The layer of `shape`, reading the camera from `view`, the sprites' textures as `textures` and `pages` bind
    /// them, and its own group as `group` declares it.
    pub(crate) fn new(
        device: &Device,
        (view, textures, pages): (&ViewUniform, &GpuTextures, &GpuPages),
        group: &wgpu::BindGroupLayout,
        shape: LayerShape,
    ) -> Self {
        let (plain, packed) = shape.fragments;
        let pipelines = SpritePipelines::new(
            device,
            view,
            textures,
            pages,
            &SpritePipelinesShape {
                shader: shape.shader,
                vertex: shape.vertex,
                plain: SpriteEntry {
                    label: shape.label,
                    fragment: plain,
                },
                packed: SpriteEntry {
                    label: shape.label,
                    fragment: packed,
                },
                groups: &[group],
                targets: &[Some(ColorTargetState::from(shape.format))],
                depth_stencil: shape.depth.map(|_| depth_stencil_state()),
            },
        );
        Self {
            shape,
            pipelines,
            targets: None,
        }
    }

    /// Follows a scene of `size` pixels.
    pub(crate) fn prepare(&mut self, device: &Device, size: UVec2) {
        let size = size.max(UVec2::ONE);
        if self
            .targets
            .as_ref()
            .is_some_and(|targets| targets.size == size)
        {
            return;
        }
        let image = RenderTarget {
            label: self.shape.label,
            format: self.shape.format,
        };
        self.targets = Some(Targets {
            image: image.create_with_usage(device, size, self.shape.usage),
            depth: self.shape.depth.map(|label| {
                RenderTarget {
                    label,
                    format: DEPTH_FORMAT,
                }
                .create(device, size)
            }),
            size,
        });
    }

    /// Records the pass drawing `sprites`, seen through `view`, the layer's own `group` bound, into the layer;
    /// returns its draw calls.
    pub(crate) fn record(
        &self,
        encoder: &mut CommandEncoder,
        timer: &mut GpuTimer,
        (sprites, view): (&FrameSprites<'_>, &ViewUniform),
        group: &BindGroup,
    ) -> u32 {
        let Some(targets) = &self.targets else {
            return 0;
        };
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some(self.shape.label),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &targets.image,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    // Nothing: 0.
                    load: LoadOp::Clear(Color::TRANSPARENT),
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: targets.depth.as_ref().map(|depth| {
                RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(FAR_DEPTH),
                        store: StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }
            }),
            timestamp_writes: timer.pass(self.shape.label),
            ..RenderPassDescriptor::default()
        });
        pass.set_bind_group(LAYER_GROUP, group, &[]);
        sprites.draw(&mut pass, &self.pipelines, view)
    }

    /// The layer's image, once [`prepare`](Self::prepare)d.
    pub(crate) fn image(&self) -> &TextureView {
        &self
            .targets
            .as_ref()
            .expect("a layer is prepared before it is read")
            .image
    }
}
