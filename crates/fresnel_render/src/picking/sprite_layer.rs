//! The picking's layers: the frame's sprites drawn again into an image of entities (`shaders/picking_ids.wgsl`),
//! without the temporal anti-aliasing's jitter, so that the layers stay still where the picture settles.
//!
//! - The **id layer**: each pixel keeps the entity whose sprite shows there, as the G-buffer keeps its colors (the
//!   same coverage, the same depth per pixel, the nearest kept). Picks read it back.
//! - The **selection mask**: each pixel a selected entity's sprite covers, hidden or not. The outline is drawn
//!   around it: sprites touching at the same depth (two tiles' coinciding edges), whose pixels the depth test
//!   shares out unevenly, leave it whole.

use fresnel_core::math::UVec2;
use wgpu::{
    BindGroup, Color, ColorTargetState, CommandEncoder, Device, LoadOp, Operations,
    RenderPassColorAttachment, RenderPassDepthStencilAttachment, RenderPassDescriptor, StoreOp,
    TextureFormat, TextureUsages, TextureView,
};

use super::ID_SHADER;
use crate::gbuffer::{DEPTH_FORMAT, FAR_DEPTH, depth_stencil_state};
use crate::gpu_pages::GpuPages;
use crate::gpu_textures::GpuTextures;
use crate::gpu_timer::GpuTimer;
use crate::render_target::RenderTarget;
use crate::sprite_pass::{FrameSprites, SpriteEntry, SpritePipelines, SpritePipelinesShape};
use crate::view_uniform::ViewUniform;

/// The vertex entry point of the layers: sprites without the jitter, with their entity.
const VERTEX_IDS: &str = "vertex_ids";
/// Where the layers read the sprites' entities and the selection: after the view and the textures.
const ENTITIES_GROUP: u32 = 2;

/// What a layer is.
#[derive(Clone, Copy, Debug)]
pub(super) struct LayerShape {
    /// The pass, its pipelines and its image: its name in graphics debuggers and the GPU timings.
    pub(super) label: &'static str,
    pub(super) format: TextureFormat,
    /// The fragment entry points of plain sprites, then packed ones.
    pub(super) fragments: (&'static str, &'static str),
    /// The name of its depth buffer, if the nearest sprite wins each pixel; without one, every sprite drawn does.
    pub(super) depth: Option<&'static str>,
    /// What the image is used for besides being drawn into and read.
    pub(super) usage: TextureUsages,
}

/// The id layer: the index of the entity shown at each pixel, plus one; 0 where none is. Copied from where a pick
/// reads it.
pub(super) const ID_LAYER: LayerShape = LayerShape {
    label: "render.picking.ids",
    format: TextureFormat::R32Uint,
    fragments: ("fragment_ids_plain", "fragment_ids_packed"),
    depth: Some("render.picking.depth"),
    usage: TextureUsages::COPY_SRC,
};

/// The selection mask: 1 where a selected entity's sprite covers the pixel, 0 elsewhere.
pub(super) const SELECTION_MASK: LayerShape = LayerShape {
    label: "render.picking.mask",
    format: TextureFormat::R8Uint,
    fragments: ("fragment_mask_plain", "fragment_mask_packed"),
    depth: None,
    usage: TextureUsages::empty(),
};

/// A layer's pipelines and images, at the scene panel's size.
pub(super) struct SpriteLayer {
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
    /// them, and the sprites' entities as `entities` declares them.
    pub(super) fn new(
        device: &Device,
        (view, textures, pages): (&ViewUniform, &GpuTextures, &GpuPages),
        entities: &wgpu::BindGroupLayout,
        shape: LayerShape,
    ) -> Self {
        let (plain, packed) = shape.fragments;
        let pipelines = SpritePipelines::new(
            device,
            view,
            textures,
            pages,
            &SpritePipelinesShape {
                shader: ID_SHADER,
                vertex: VERTEX_IDS,
                plain: SpriteEntry {
                    label: shape.label,
                    fragment: plain,
                },
                packed: SpriteEntry {
                    label: shape.label,
                    fragment: packed,
                },
                groups: &[entities],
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

    /// Follows a scene panel of `size` pixels.
    pub(super) fn prepare(&mut self, device: &Device, size: UVec2) {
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

    /// Records the pass drawing `sprites`, seen through `view`, their entities bound by `entities`, into the layer;
    /// returns its draw calls.
    pub(super) fn record(
        &self,
        encoder: &mut CommandEncoder,
        timer: &mut GpuTimer,
        (sprites, view): (&FrameSprites<'_>, &ViewUniform),
        entities: &BindGroup,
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
                    // No entity: 0.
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
        pass.set_bind_group(ENTITIES_GROUP, entities, &[]);
        sprites.draw(&mut pass, &self.pipelines, view)
    }

    /// The layer's image, once [`prepare`](Self::prepare)d.
    pub(super) fn image(&self) -> &TextureView {
        &self
            .targets
            .as_ref()
            .expect("a layer is prepared before it is read")
            .image
    }
}
