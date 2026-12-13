//! Picks: an area of the id layer copied into a buffer the GPU maps once the frame is done, read a few frames later
//! as the entities showing there. One pick is on its way at a time: a new one replaces it.

use std::collections::BTreeSet;

use wgpu::{CommandEncoder, Device, TextureView};

use super::{PickArea, entity_index};
use crate::readback::{ImageLayout, ReadbackBuffer};

/// Name of the buffers of picks in graphics debuggers.
const LABEL: &str = "render.picking.pick";
/// Bytes of a pixel of the id layer: one `u32`.
const PIXEL_BYTES: u32 = u32::BITS / 8;

/// The pick on its way back, and the latest received.
#[derive(Default)]
pub(super) struct PickReadback {
    on_its_way: Option<SentPick>,
    received: Option<Vec<u32>>,
}

/// A pick sent: the buffer the area is copied into, and how its rows lie in it.
struct SentPick {
    buffer: ReadbackBuffer,
    layout: ImageLayout,
}

impl PickReadback {
    /// Records into `encoder` the copy of `area` of the id layer `ids`, sent back once the GPU has finished the
    /// frame; replaces the pick on its way, if any.
    pub(super) fn send(
        &mut self,
        device: &Device,
        encoder: &mut CommandEncoder,
        ids: &TextureView,
        area: PickArea,
    ) {
        let layout = ImageLayout::new(area.min, area.max - area.min, PIXEL_BYTES);
        let buffer = ReadbackBuffer::new(device, LABEL, layout.bytes());
        layout.copy(encoder, ids.texture(), buffer.buffer());
        buffer.map_on_submit(encoder);
        self.on_its_way = Some(SentPick { buffer, layout });
    }

    /// Reads the pick on its way if the GPU has sent it back (the device must have been polled). A pick whose
    /// bytes are lost (GPU lost) gives no entity.
    pub(super) fn receive(&mut self) {
        let Some(sent) = &self.on_its_way else {
            return;
        };
        let mut received = None;
        let is_back = sent.buffer.receive(|bytes| {
            received = Some(bytes.map_or_else(Vec::new, |bytes| entities(sent.layout, bytes)));
        });
        if is_back {
            self.on_its_way = None;
            self.received = received;
        }
    }

    /// The indices of the entities showing in the latest pick received, sorted, once.
    pub(super) fn take(&mut self) -> Option<Vec<u32>> {
        self.received.take()
    }
}

/// The indices of the entities in `bytes`, laid out as `layout` says, sorted, each once.
fn entities(layout: ImageLayout, bytes: &[u8]) -> Vec<u32> {
    let indices: BTreeSet<u32> = layout
        .rows(bytes)
        .flat_map(|row| row.as_chunks::<{ PIXEL_BYTES as usize }>().0)
        .filter_map(|pixel| entity_index(u32::from_ne_bytes(*pixel)))
        .collect();
    indices.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use fresnel_core::math::UVec2;

    use super::*;
    use crate::picking::layer_id;

    #[test]
    fn a_pick_gives_each_entity_shown_once_and_skips_the_padding() {
        let layout = ImageLayout::new(UVec2::ZERO, UVec2::new(2, 2), PIXEL_BYTES);
        let row_bytes = (layout.bytes() / 2) as usize;
        let row = |pixels: [u32; 2], padding: u32| {
            let mut bytes: Vec<u8> = pixels.iter().flat_map(|id| id.to_ne_bytes()).collect();
            bytes.resize(row_bytes, 0);
            // What lies in the padding is no pixel.
            bytes[8..12].copy_from_slice(&padding.to_ne_bytes());
            bytes
        };
        let bytes = [
            row([layer_id(9), 0], layer_id(3)),
            row([layer_id(9), layer_id(2)], layer_id(3)),
        ]
        .concat();
        assert_eq!(entities(layout, &bytes), [2, 9]);
    }
}
