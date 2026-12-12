//! The id layer: the frame's sprites drawn again, each pixel keeping the entity whose sprite shows there
//! (`shaders/picking_ids.wgsl`), as the G-buffer keeps its colors, without the temporal anti-aliasing's jitter.

use fresnel_core::math::UVec2;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingType, Buffer, BufferBindingType, BufferUsages, Color,
    ColorTargetState, CommandEncoder, Device, LoadOp, Operations, Queue, RenderPassColorAttachment,
    RenderPassDepthStencilAttachment, RenderPassDescriptor, ShaderStages, StoreOp, TextureFormat,
    TextureUsages, TextureView,
};

use super::{ID_SHADER, layer_id};
use crate::frame_buffer::{BufferContents, FrameBuffer};
use crate::gbuffer::{DEPTH_FORMAT, FAR_DEPTH, depth_stencil_state};
use crate::gpu_pages::GpuPages;
use crate::gpu_textures::GpuTextures;
use crate::gpu_timer::GpuTimer;
use crate::render_target::RenderTarget;
use crate::sprite_list::SpriteList;
use crate::sprite_pass::{FrameSprites, SpriteEntry, SpritePipelines, SpritePipelinesShape};
use crate::view_uniform::ViewUniform;

/// The pass, and its name in the GPU timings.
const LABEL: &str = "render.picking.ids";
/// The id layer: the index of the entity shown at each pixel, plus one; 0 where none is.
const IDS: RenderTarget = RenderTarget {
    label: LABEL,
    format: TextureFormat::R32Uint,
};
/// The depth buffer keeping the nearest sprite at each pixel of the id layer.
const DEPTH: RenderTarget = RenderTarget {
    label: "render.picking.depth",
    format: DEPTH_FORMAT,
};
/// The entity of each sprite: as many as sprites, starting at a thousand.
const ENTITIES: BufferContents = BufferContents {
    label: "render.picking.entities",
    items: "sprite entities",
    initial_capacity: 1024,
    group_len: 1,
    usage: BufferUsages::STORAGE,
};
/// Where the shader reads the sprites' entities: group 2, after the view and the textures.
const ENTITIES_BINDING: u32 = 0;

/// The id layer's pipelines, the sprites' entities, and the layer itself, at the scene panel's size.
pub(super) struct IdLayer {
    pipelines: SpritePipelines,
    /// How the shader declares the sprites' entities.
    layout: BindGroupLayout,
    entities: FrameBuffer<u32>,
    /// The frame's entities, kept from frame to frame: once it fits the busiest frame, preparing allocates nothing.
    ids: Vec<u32>,
    /// The bind group of the entities' buffer, and the buffer it binds: made again when the buffer grows.
    bound: Option<(BindGroup, Buffer)>,
    targets: Option<Targets>,
}

/// The id layer and its depth buffer, at one size.
struct Targets {
    ids: TextureView,
    depth: TextureView,
    size: UVec2,
}

impl IdLayer {
    /// The pipelines, reading the camera from `view`, and the sprites' textures as `textures` and `pages` bind them.
    pub(super) fn new(
        device: &Device,
        view: &ViewUniform,
        textures: &GpuTextures,
        pages: &GpuPages,
    ) -> Self {
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some(LABEL),
            entries: &[BindGroupLayoutEntry {
                binding: ENTITIES_BINDING,
                visibility: ShaderStages::VERTEX,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let pipelines = SpritePipelines::new(
            device,
            view,
            textures,
            pages,
            &SpritePipelinesShape {
                shader: ID_SHADER,
                vertex: "vertex_ids",
                plain: SpriteEntry {
                    label: "render.picking.ids.plain",
                    fragment: "fragment_ids_plain",
                },
                packed: SpriteEntry {
                    label: "render.picking.ids.packed",
                    fragment: "fragment_ids_packed",
                },
                groups: &[&layout],
                targets: &[Some(ColorTargetState::from(IDS.format))],
                depth_stencil: depth_stencil_state(),
            },
        );
        Self {
            pipelines,
            layout,
            entities: FrameBuffer::new(device, ENTITIES),
            ids: Vec::new(),
            bound: None,
            targets: None,
        }
    }

    /// Copies the entity of each sprite of `sprites` to the GPU, and follows a scene panel of `size` pixels.
    pub(super) fn prepare(
        &mut self,
        device: &Device,
        queue: &Queue,
        sprites: &SpriteList,
        size: UVec2,
    ) {
        self.ids.clear();
        self.ids.extend(sprites.entity_indices().map(layer_id));
        self.entities.write(device, queue, &self.ids);
        let buffer = self.entities.buffer();
        if self.bound.as_ref().is_none_or(|(_, bound)| bound != buffer) {
            let group = device.create_bind_group(&BindGroupDescriptor {
                label: Some(LABEL),
                layout: &self.layout,
                entries: &[BindGroupEntry {
                    binding: ENTITIES_BINDING,
                    resource: buffer.as_entire_binding(),
                }],
            });
            self.bound = Some((group, buffer.clone()));
        }
        let size = size.max(UVec2::ONE);
        if self
            .targets
            .as_ref()
            .is_none_or(|targets| targets.size != size)
        {
            self.targets = Some(Targets {
                // Copied from where a pick reads it.
                ids: IDS.create_with_usage(device, size, TextureUsages::COPY_SRC),
                depth: DEPTH.create(device, size),
                size,
            });
        }
    }

    /// Records the pass drawing `sprites`, seen through `view`, into the id layer; returns its draw calls.
    pub(super) fn record(
        &self,
        encoder: &mut CommandEncoder,
        timer: &mut GpuTimer,
        sprites: &FrameSprites<'_>,
        view: &ViewUniform,
    ) -> u32 {
        let (Some(targets), Some((group, _))) = (&self.targets, &self.bound) else {
            return 0;
        };
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some(LABEL),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &targets.ids,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    // No entity: 0.
                    load: LoadOp::Clear(Color::TRANSPARENT),
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: &targets.depth,
                depth_ops: Some(Operations {
                    load: LoadOp::Clear(FAR_DEPTH),
                    store: StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: timer.pass(LABEL),
            ..RenderPassDescriptor::default()
        });
        pass.set_bind_group(2, group, &[]);
        sprites.draw(&mut pass, &self.pipelines, view)
    }

    /// The id layer, once [`prepare`](Self::prepare)d.
    pub(super) fn ids(&self) -> &TextureView {
        &self
            .targets
            .as_ref()
            .expect("the id layer is prepared before it is read")
            .ids
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_uniform::assert_shader_is_valid;

    #[test]
    fn shader_compiles() {
        assert_shader_is_valid(ID_SHADER);
    }
}
