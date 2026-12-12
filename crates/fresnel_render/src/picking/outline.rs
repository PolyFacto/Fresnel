//! The outline of the selected entities, blended over the scene's picture from the id layer
//! (`shaders/picking_outline.wgsl`).

use fresnel_ecs::Entity;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, BlendState, Buffer, BufferBindingType,
    BufferUsages, CommandEncoder, Device, LoadOp, Operations, Queue, RenderPassColorAttachment,
    RenderPassDescriptor, RenderPipeline, ShaderStages, StoreOp, TextureFormat, TextureSampleType,
    TextureView, TextureViewDimension,
};

use crate::frame_buffer::{BufferContents, FrameBuffer};
use crate::gpu_timer::GpuTimer;
use crate::screen_pass::{FRAGMENT_MAIN, ScreenPipeline, draw_screen_triangle};

/// The pass, and its name in the GPU timings.
const LABEL: &str = "render.picking.outline";
/// The outline's shader, after the triangle covering the screen.
const SHADER: &str = concat!(
    include_str!("../shaders/screen_triangle.wgsl"),
    include_str!("../shaders/picking_outline.wgsl")
);
/// The selected entities, a bit each by index: 32 words hold the first thousand.
const SELECTED: BufferContents = BufferContents {
    label: "render.picking.selected",
    items: "words of selected entities",
    initial_capacity: 32,
    group_len: 1,
    usage: BufferUsages::STORAGE,
};
/// Where the shader reads the id layer, in group 0.
const IDS_BINDING: u32 = 0;
/// Where the shader reads the selected entities, in group 0.
const SELECTED_BINDING: u32 = 1;

/// The outline's pipeline and the selected entities.
pub(super) struct OutlinePass {
    pipeline: RenderPipeline,
    layout: BindGroupLayout,
    selected: FrameBuffer<u32>,
    /// The selected entities as the shader reads them: bit `index % 32` of word `index / 32`. Never shorter than
    /// the most words a frame wrote: words a past frame set are cleared, so that the shader, which reads the whole
    /// buffer, finds only this frame's.
    words: Vec<u32>,
    /// Whether an entity is selected: the frame shows an outline.
    is_shown: bool,
    /// The bind group, the id layer and the buffer it binds: made again when either changes.
    bound: Option<(BindGroup, TextureView, Buffer)>,
}

impl OutlinePass {
    /// The pass, drawing into images of `format`.
    pub(super) fn new(device: &Device, format: TextureFormat) -> Self {
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some(LABEL),
            entries: &[
                BindGroupLayoutEntry {
                    binding: IDS_BINDING,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Uint,
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: SELECTED_BINDING,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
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
            selected: FrameBuffer::new(device, SELECTED),
            words: Vec::new(),
            is_shown: false,
            bound: None,
        }
    }

    /// Copies the `selected` entities to the GPU.
    pub(super) fn prepare(&mut self, device: &Device, queue: &Queue, selected: &[Entity]) {
        self.is_shown = !selected.is_empty();
        if !self.is_shown {
            return;
        }
        set_bits(
            &mut self.words,
            selected.iter().map(|entity| entity.index()),
        );
        self.selected.write(device, queue, &self.words);
    }

    /// Whether the frame shows an outline: an entity is selected.
    pub(super) fn is_shown(&self) -> bool {
        self.is_shown
    }

    /// Records the pass blending the outline of the selected entities, found in `ids`, over `image`; returns its
    /// draw calls.
    pub(super) fn record(
        &mut self,
        encoder: &mut CommandEncoder,
        timer: &mut GpuTimer,
        device: &Device,
        ids: &TextureView,
        image: &TextureView,
    ) -> u32 {
        if !self.is_shown {
            return 0;
        }
        let buffer = self.selected.buffer();
        let is_stale = self
            .bound
            .as_ref()
            .is_none_or(|(_, bound_ids, bound_buffer)| bound_ids != ids || bound_buffer != buffer);
        if is_stale {
            let group = device.create_bind_group(&BindGroupDescriptor {
                label: Some(LABEL),
                layout: &self.layout,
                entries: &[
                    BindGroupEntry {
                        binding: IDS_BINDING,
                        resource: BindingResource::TextureView(ids),
                    },
                    BindGroupEntry {
                        binding: SELECTED_BINDING,
                        resource: buffer.as_entire_binding(),
                    },
                ],
            });
            self.bound = Some((group, ids.clone(), buffer.clone()));
        }
        let Some((group, _, _)) = &self.bound else {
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

/// Sets `words` to a bit for each of `indices`: bit `index % 32` of word `index / 32`, every other bit cleared.
/// Grows `words` to hold the largest index, never shrinks it.
fn set_bits(words: &mut Vec<u32>, indices: impl IntoIterator<Item = u32>) {
    words.fill(0);
    for index in indices {
        let word = (index / u32::BITS) as usize;
        if word >= words.len() {
            words.resize(word + 1, 0);
        }
        words[word] |= 1 << (index % u32::BITS);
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

    #[test]
    fn each_selected_entity_sets_its_bit_and_only_this_frame_s_stay() {
        let mut words = Vec::new();
        set_bits(&mut words, [0, 33, 34]);
        assert_eq!(words, [1, 0b110]);
        set_bits(&mut words, [5]);
        assert_eq!(
            words,
            [1 << 5, 0],
            "the past frame's bits cleared, the words kept"
        );
    }
}
