//! Picks: an area of the id layer copied into a buffer the GPU maps once the frame is done, read a few frames later
//! as the entities showing there. One pick is on its way at a time: a new one replaces it.

use std::collections::BTreeSet;

use fresnel_core::math::UVec2;
use wgpu::{
    BufferAddress, COPY_BYTES_PER_ROW_ALIGNMENT, CommandEncoder, Device, Extent3d, Origin3d,
    TexelCopyBufferInfo, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect, TextureView,
};

use super::{PickArea, entity_index};
use crate::readback::ReadbackBuffer;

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
    layout: PickLayout,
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
        let layout = PickLayout::of(area);
        let buffer = ReadbackBuffer::new(device, LABEL, layout.bytes());
        encoder.copy_texture_to_buffer(
            TexelCopyTextureInfo {
                texture: ids.texture(),
                mip_level: 0,
                origin: Origin3d {
                    x: area.min.x,
                    y: area.min.y,
                    z: 0,
                },
                aspect: TextureAspect::All,
            },
            TexelCopyBufferInfo {
                buffer: buffer.buffer(),
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(layout.row_bytes),
                    rows_per_image: None,
                },
            },
            Extent3d {
                width: layout.size.x,
                height: layout.size.y,
                depth_or_array_layers: 1,
            },
        );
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
            received = Some(bytes.map_or_else(Vec::new, |bytes| sent.layout.entities(bytes)));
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

/// How an area's pixels lie in the buffer it is copied into: row after row, each padded to the GPU's alignment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PickLayout {
    /// Pixels across and down.
    size: UVec2,
    /// Bytes from a row to the next.
    row_bytes: u32,
}

impl PickLayout {
    /// The layout of `area`'s pixels.
    fn of(area: PickArea) -> Self {
        let size = area.max - area.min;
        Self {
            size,
            row_bytes: (size.x * PIXEL_BYTES).next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT),
        }
    }

    /// Bytes of the buffer: every row padded, the last one too.
    fn bytes(self) -> BufferAddress {
        BufferAddress::from(self.row_bytes) * BufferAddress::from(self.size.y)
    }

    /// The indices of the entities in `bytes`, laid out as this says, sorted, each once.
    fn entities(self, bytes: &[u8]) -> Vec<u32> {
        let row_len = (self.size.x * PIXEL_BYTES) as usize;
        let indices: BTreeSet<u32> = bytes
            .chunks(self.row_bytes as usize)
            .flat_map(|row| row[..row_len].as_chunks::<{ PIXEL_BYTES as usize }>().0)
            .filter_map(|pixel| entity_index(u32::from_ne_bytes(*pixel)))
            .collect();
        indices.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picking::layer_id;

    #[test]
    fn rows_are_padded_to_the_gpu_s_alignment() {
        let layout = PickLayout::of(PickArea {
            min: UVec2::new(4, 4),
            max: UVec2::new(7, 6),
        });
        assert_eq!(layout.size, UVec2::new(3, 2));
        assert_eq!(layout.row_bytes, COPY_BYTES_PER_ROW_ALIGNMENT);
        assert_eq!(
            layout.bytes(),
            2 * BufferAddress::from(COPY_BYTES_PER_ROW_ALIGNMENT)
        );
    }

    #[test]
    fn a_pick_gives_each_entity_shown_once_and_skips_the_padding() {
        let layout = PickLayout::of(PickArea {
            min: UVec2::ZERO,
            max: UVec2::new(2, 2),
        });
        let row = |pixels: [u32; 2], padding: u32| {
            let mut bytes: Vec<u8> = pixels.iter().flat_map(|id| id.to_ne_bytes()).collect();
            bytes.resize(layout.row_bytes as usize, 0);
            // What lies in the padding is no pixel.
            bytes[8..12].copy_from_slice(&padding.to_ne_bytes());
            bytes
        };
        let bytes = [
            row([layer_id(9), 0], layer_id(3)),
            row([layer_id(9), layer_id(2)], layer_id(3)),
        ]
        .concat();
        assert_eq!(layout.entities(&bytes), [2, 9]);
    }
}
