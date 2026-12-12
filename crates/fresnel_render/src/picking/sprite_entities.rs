//! What the picking's sprite passes read besides the sprites (`shaders/picking_ids.wgsl`, group 2): the entity of
//! each sprite, and the selected entities.

use fresnel_ecs::Entity;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingType, Buffer, BufferBindingType, BufferUsages, Device, Queue,
    ShaderStages,
};

use super::layer_id;
use crate::frame_buffer::{BufferContents, FrameBuffer};
use crate::sprite_list::SpriteList;

/// Name of the group in graphics debuggers.
const LABEL: &str = "render.picking.entities";
/// The entity of each sprite: as many as sprites, starting at a thousand.
const ENTITIES: BufferContents = BufferContents {
    label: LABEL,
    items: "sprite entities",
    initial_capacity: 1024,
    group_len: 1,
    usage: BufferUsages::STORAGE,
};
/// The selected entities, a bit each by index: 32 words hold the first thousand.
const SELECTED: BufferContents = BufferContents {
    label: "render.picking.selected",
    items: "words of selected entities",
    initial_capacity: 32,
    group_len: 1,
    usage: BufferUsages::STORAGE,
};
/// Where the shader reads the sprites' entities, in group 2.
const ENTITIES_BINDING: u32 = 0;
/// Where the shader reads the selected entities, in group 2.
const SELECTED_BINDING: u32 = 1;

/// The sprites' entities and the selected entities, on the GPU, and their bind group.
pub(super) struct SpriteEntities {
    layout: BindGroupLayout,
    entities: FrameBuffer<u32>,
    /// The frame's entities, kept from frame to frame: once it fits the busiest frame, preparing allocates nothing.
    ids: Vec<u32>,
    selected: FrameBuffer<u32>,
    /// The selected entities as the shader reads them: bit `index % 32` of word `index / 32`. Never shorter than
    /// the most words a frame wrote: words a past frame set are cleared, so that the shader, which reads the whole
    /// buffer, finds only this frame's.
    words: Vec<u32>,
    /// Whether an entity is selected.
    has_selection: bool,
    /// The bind group, and the buffers it binds: made again when either grows.
    bound: Option<(BindGroup, Buffer, Buffer)>,
}

impl SpriteEntities {
    pub(super) fn new(device: &Device) -> Self {
        let storage = |binding, visibility| BindGroupLayoutEntry {
            binding,
            visibility,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some(LABEL),
            entries: &[
                storage(ENTITIES_BINDING, ShaderStages::VERTEX),
                storage(SELECTED_BINDING, ShaderStages::FRAGMENT),
            ],
        });
        Self {
            layout,
            entities: FrameBuffer::new(device, ENTITIES),
            ids: Vec::new(),
            selected: FrameBuffer::new(device, SELECTED),
            words: Vec::new(),
            has_selection: false,
            bound: None,
        }
    }

    /// How the shader declares the group.
    pub(super) fn layout(&self) -> &BindGroupLayout {
        &self.layout
    }

    /// Copies the `selected` entities to the GPU.
    pub(super) fn select(&mut self, device: &Device, queue: &Queue, selected: &[Entity]) {
        self.has_selection = !selected.is_empty();
        if self.has_selection {
            set_bits(
                &mut self.words,
                selected.iter().map(|entity| entity.index()),
            );
            self.selected.write(device, queue, &self.words);
        }
    }

    /// Whether an entity is selected.
    pub(super) fn has_selection(&self) -> bool {
        self.has_selection
    }

    /// Copies the entity of each sprite of `sprites` to the GPU, and binds the buffers.
    pub(super) fn prepare(&mut self, device: &Device, queue: &Queue, sprites: &SpriteList) {
        self.ids.clear();
        self.ids.extend(sprites.entity_indices().map(layer_id));
        self.entities.write(device, queue, &self.ids);
        let (entities, selected) = (self.entities.buffer(), self.selected.buffer());
        let is_stale = self
            .bound
            .as_ref()
            .is_none_or(|(_, bound_entities, bound_selected)| {
                bound_entities != entities || bound_selected != selected
            });
        if is_stale {
            let group = device.create_bind_group(&BindGroupDescriptor {
                label: Some(LABEL),
                layout: &self.layout,
                entries: &[
                    BindGroupEntry {
                        binding: ENTITIES_BINDING,
                        resource: entities.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: SELECTED_BINDING,
                        resource: selected.as_entire_binding(),
                    },
                ],
            });
            self.bound = Some((group, entities.clone(), selected.clone()));
        }
    }

    /// The group, once [`prepare`](Self::prepare)d.
    pub(super) fn group(&self) -> Option<&BindGroup> {
        self.bound.as_ref().map(|(group, _, _)| group)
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
