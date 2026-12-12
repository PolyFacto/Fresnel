//! What an editor's scene view asks of the scene besides its picture (ADR 0066): the outline of the selected
//! entities over the picture, around every pixel their sprites cover (the selection mask), and the entities showing
//! in an area of it (the id layer), sent back to the CPU. Made the first time an editor draws its scene ([`Renderer::render_ui`]); a game never
//! builds it.
//!
//! [`Renderer::render_ui`]: crate::Renderer::render_ui

mod outline;
mod pick;
mod sprite_entities;
mod sprite_layer;

use fresnel_core::math::UVec2;
use fresnel_ecs::Entity;
use wgpu::{CommandEncoder, Device, Queue, TextureFormat, TextureView};

use crate::gpu_pages::GpuPages;
use crate::gpu_textures::GpuTextures;
use crate::gpu_timer::GpuTimer;
use crate::sprite_list::SpriteList;
use crate::sprite_pass::FrameSprites;
use crate::view_uniform::{ViewUniform, with_view};
use outline::OutlinePass;
use pick::PickReadback;
use sprite_entities::SpriteEntities;
use sprite_layer::{ID_LAYER, SELECTION_MASK, SpriteLayer};

/// The sprites' shader, with the picking layers' vertex and fragment shaders (`picking/sprite_layer.rs`): here,
/// where the shaders' paths start.
const ID_SHADER: &str = with_view!(
    "shaders/octahedral.wgsl",
    "shaders/thickness.wgsl",
    "shaders/sprites.wgsl",
    "shaders/picking_ids.wgsl"
);

/// What an editor marks on the scene it shows in a panel, and asks of it, in a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneSelection<'a> {
    /// The entities outlined over the picture: the pixels around their sprites, hidden or not.
    pub selected: &'a [Entity],
    /// The area of the panel whose entities to send back, a few frames later
    /// ([`Renderer::take_picked`](crate::Renderer::take_picked)).
    pub pick: Option<PickArea>,
}

/// An area of the scene panel, in its pixels from its top-left corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickArea {
    /// The top-left pixel, included.
    pub min: UVec2,
    /// The bottom-right corner, excluded: one pixel past `min` for a single pixel.
    pub max: UVec2,
}

impl PickArea {
    /// The single pixel at `pixel`.
    #[must_use]
    pub fn pixel(pixel: UVec2) -> Self {
        Self {
            min: pixel,
            max: pixel + UVec2::ONE,
        }
    }

    /// The area within a panel of `size` pixels; `None` if none of it is.
    fn within(self, size: UVec2) -> Option<Self> {
        let (min, max) = (self.min.min(size), self.max.min(size));
        (min.cmplt(max).all()).then_some(Self { min, max })
    }
}

/// The picking's layers, the outline, and the picks on their way back.
pub(crate) struct ScenePicking {
    entities: SpriteEntities,
    ids: SpriteLayer,
    mask: SpriteLayer,
    outline: OutlinePass,
    pick: PickReadback,
    /// The area the frame picks, within the panel.
    requested: Option<PickArea>,
}

impl ScenePicking {
    /// The layers, reading the camera from `view` and the sprites' textures as `textures` and `pages` bind them,
    /// and the outline, drawn into images of `format`.
    pub(crate) fn new(
        device: &Device,
        view: &ViewUniform,
        (textures, pages): (&GpuTextures, &GpuPages),
        format: TextureFormat,
    ) -> Self {
        let entities = SpriteEntities::new(device);
        let reads = (view, textures, pages);
        Self {
            ids: SpriteLayer::new(device, reads, entities.layout(), ID_LAYER),
            mask: SpriteLayer::new(device, reads, entities.layout(), SELECTION_MASK),
            entities,
            outline: OutlinePass::new(device, format),
            pick: PickReadback::default(),
            requested: None,
        }
    }

    /// Copies to the GPU what the frame needs of `selection`, for a scene panel of `size` pixels whose sprites are
    /// `sprites`: their entities, if the frame outlines or picks, and the entities selected.
    pub(crate) fn prepare(
        &mut self,
        (device, queue): (&Device, &Queue),
        sprites: &SpriteList,
        size: UVec2,
        selection: &SceneSelection<'_>,
    ) {
        self.requested = selection.pick.and_then(|area| area.within(size));
        self.entities.select(device, queue, selection.selected);
        let is_outlined = self.entities.has_selection();
        if is_outlined || self.requested.is_some() {
            self.entities.prepare(device, queue, sprites);
        }
        if is_outlined {
            self.mask.prepare(device, size);
        }
        if self.requested.is_some() {
            self.ids.prepare(device, size);
        }
    }

    /// Records the frame's work into `encoder`, the `sprites` seen through `view`: the selection mask and the
    /// outline over `image`, the scene's picture, if the frame outlines; the id layer and the copy of the picked
    /// area, sent back, if it picks. Returns the draw calls.
    pub(crate) fn record(
        &mut self,
        encoder: &mut CommandEncoder,
        timer: &mut GpuTimer,
        sprites: (&FrameSprites<'_>, &ViewUniform),
        (device, image): (&Device, &TextureView),
    ) -> u32 {
        let Some(entities) = self.entities.group() else {
            return 0;
        };
        let mut draws = 0;
        if self.entities.has_selection() {
            draws += self.mask.record(encoder, timer, sprites, entities);
            draws += self
                .outline
                .record(encoder, timer, device, (self.mask.image(), image));
        }
        if let Some(area) = self.requested.take() {
            draws += self.ids.record(encoder, timer, sprites, entities);
            self.pick.send(device, encoder, self.ids.image(), area);
        }
        draws
    }

    /// Reads the pick the GPU has sent back since the previous frame, if any (the device must have been polled).
    pub(crate) fn receive(&mut self) {
        self.pick.receive();
    }

    /// The entities of the latest pick received, once: see [`Renderer::take_picked`](crate::Renderer::take_picked).
    pub(crate) fn take_picked(&mut self) -> Option<Vec<u32>> {
        self.pick.take()
    }
}

/// The value of the id layer for the entity of index `index`: the index plus one, 0 standing for no entity. The
/// index past the last (`u32::MAX`), which no world reaches, would read as none.
fn layer_id(index: u32) -> u32 {
    index.wrapping_add(1)
}

/// The index of the entity of id layer value `id`; `None` for no entity.
fn entity_index(id: u32) -> Option<u32> {
    id.checked_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layers_shader_compiles() {
        crate::view_uniform::assert_shader_is_valid(ID_SHADER);
    }

    #[test]
    fn the_id_layer_keeps_zero_for_no_entity() {
        assert_eq!(layer_id(0), 1);
        assert_eq!(entity_index(layer_id(41)), Some(41));
        assert_eq!(entity_index(0), None);
    }

    #[test]
    fn a_pick_keeps_to_the_panel() {
        let size = UVec2::new(100, 50);
        assert_eq!(
            PickArea::pixel(UVec2::new(10, 20)).within(size),
            Some(PickArea {
                min: UVec2::new(10, 20),
                max: UVec2::new(11, 21)
            })
        );
        let across = PickArea {
            min: UVec2::new(90, 40),
            max: UVec2::new(200, 200),
        };
        assert_eq!(across.within(size).map(|area| area.max), Some(size));
        assert_eq!(PickArea::pixel(UVec2::new(100, 0)).within(size), None);
    }
}
