//! Results the GPU sends back to the CPU without anyone waiting: at the end of a frame, the GPU copies a small
//! buffer into one of a ring of readback buffers, which it maps once it has finished the frame; a later frame
//! reads it. Results arrive a few frames late, and a frame that finds every buffer still on its way sends none.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use fresnel_core::math::UVec2;
use wgpu::{
    Buffer, BufferAddress, BufferDescriptor, BufferUsages, COPY_BYTES_PER_ROW_ALIGNMENT,
    CommandEncoder, Extent3d, MapMode, Origin3d, TexelCopyBufferInfo, TexelCopyBufferLayout,
    TexelCopyTextureInfo, Texture, TextureAspect,
};

/// Frames whose results can be on their way back at once. The GPU runs up to two frames behind the CPU (frames
/// in flight), and a buffer is mapped at the first poll after the GPU finishes its frame: four leave a margin.
pub(crate) const READBACK_SLOTS: usize = 4;

/// Where a readback buffer stands, in [`Mapping`].
const FREE: u8 = 0;
/// Its frame was submitted; the GPU maps the buffer once the frame is done.
const IN_FLIGHT: u8 = 1;
/// Mapped: its bytes can be read.
const READY: u8 = 2;
/// The mapping failed (GPU lost): its bytes are lost.
const FAILED: u8 = 3;

/// A ring of [`READBACK_SLOTS`] readback buffers, used in turn, one per frame sending results.
pub(crate) struct Readback {
    slots: [ReadbackBuffer; READBACK_SLOTS],
    /// The slot of the frame being recorded.
    next: usize,
}

impl Readback {
    /// A ring of buffers of `size` bytes, named `label` in graphics debuggers.
    pub(crate) fn new(device: &wgpu::Device, label: &str, size: BufferAddress) -> Self {
        Self {
            slots: std::array::from_fn(|_| ReadbackBuffer::new(device, label, size)),
            next: 0,
        }
    }

    /// The slot the frame being recorded sends its results through, if it is free: its index, from 0 to
    /// [`READBACK_SLOTS`].
    pub(crate) fn free_slot(&self) -> Option<usize> {
        self.slots[self.next].is_free().then_some(self.next)
    }

    /// Records into `encoder` the copy of the first `size` bytes of `source` into the free slot, mapped once the
    /// GPU has finished the frame; the next frame uses the next slot. Does nothing if the slot is not free.
    pub(crate) fn send(
        &mut self,
        encoder: &mut CommandEncoder,
        source: &Buffer,
        size: BufferAddress,
    ) {
        if self.free_slot().is_none() {
            return;
        }
        let slot = &self.slots[self.next];
        encoder.copy_buffer_to_buffer(source, 0, slot.buffer(), 0, size);
        slot.map_on_submit(encoder);
        self.next = (self.next + 1) % READBACK_SLOTS;
    }

    /// Calls `read` for each slot the GPU has finished with since the previous call, from the oldest frame to the
    /// newest, with its index and its bytes (`None` if they are lost), then frees it. The device must have been
    /// polled for the mappings to complete.
    pub(crate) fn receive(&mut self, mut read: impl FnMut(usize, Option<&[u8]>)) {
        for offset in 0..READBACK_SLOTS {
            let index = (self.next + offset) % READBACK_SLOTS;
            self.slots[index].receive(|bytes| read(index, bytes));
        }
    }
}

/// How an area of an image lies in the buffer it is copied into: row after row, each padded to the GPU's
/// alignment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ImageLayout {
    /// The area's top-left pixel in the image.
    pub(crate) origin: UVec2,
    /// Pixels across and down.
    pub(crate) size: UVec2,
    /// Bytes of a pixel.
    pixel_bytes: u32,
    /// Bytes from a row to the next.
    row_bytes: u32,
}

impl ImageLayout {
    /// The layout of the `size` pixels from `origin`, of `pixel_bytes` bytes each.
    pub(crate) fn new(origin: UVec2, size: UVec2, pixel_bytes: u32) -> Self {
        Self {
            origin,
            size,
            pixel_bytes,
            row_bytes: (size.x * pixel_bytes).next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT),
        }
    }

    /// Bytes of the buffer: every row padded, the last one too.
    pub(crate) fn bytes(self) -> BufferAddress {
        BufferAddress::from(self.row_bytes) * BufferAddress::from(self.size.y)
    }

    /// Records into `encoder` the copy of the area of `texture` into `buffer`, of [`bytes`](Self::bytes) at least.
    pub(crate) fn copy(self, encoder: &mut CommandEncoder, texture: &Texture, buffer: &Buffer) {
        encoder.copy_texture_to_buffer(
            TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: Origin3d {
                    x: self.origin.x,
                    y: self.origin.y,
                    z: 0,
                },
                aspect: TextureAspect::All,
            },
            TexelCopyBufferInfo {
                buffer,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.row_bytes),
                    rows_per_image: None,
                },
            },
            Extent3d {
                width: self.size.x,
                height: self.size.y,
                depth_or_array_layers: 1,
            },
        );
    }

    /// The rows of the area in `bytes`, laid out as this says, from the top, without their padding.
    pub(crate) fn rows(self, bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
        let row_len = (self.size.x * self.pixel_bytes) as usize;
        bytes
            .chunks(self.row_bytes as usize)
            .map(move |row| &row[..row_len])
    }
}

/// A buffer the GPU copies results into, then maps for the CPU to read them, and where its mapping stands.
pub(crate) struct ReadbackBuffer {
    buffer: Buffer,
    /// [`FREE`], [`IN_FLIGHT`], [`READY`] or [`FAILED`]; set to the last two by the GPU's mapping callback.
    state: Arc<AtomicU8>,
}

impl ReadbackBuffer {
    /// A buffer of `size` bytes, named `label` in graphics debuggers, free.
    pub(crate) fn new(device: &wgpu::Device, label: &str, size: BufferAddress) -> Self {
        Self {
            buffer: device.create_buffer(&BufferDescriptor {
                label: Some(label),
                size,
                usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            state: Arc::new(AtomicU8::new(FREE)),
        }
    }

    /// The buffer, which the GPU copies into.
    pub(crate) fn buffer(&self) -> &Buffer {
        &self.buffer
    }

    /// Whether nothing is on its way back through the buffer.
    pub(crate) fn is_free(&self) -> bool {
        self.state.load(Ordering::Acquire) == FREE
    }

    /// Asks, in `encoder`, which copies into the buffer, for the buffer to be mapped once the GPU has finished
    /// the commands submitted with it.
    pub(crate) fn map_on_submit(&self, encoder: &mut CommandEncoder) {
        self.state.store(IN_FLIGHT, Ordering::Release);
        let state = Arc::clone(&self.state);
        encoder.map_buffer_on_submit(&self.buffer, MapMode::Read, .., move |result| {
            let new_state = if result.is_ok() { READY } else { FAILED };
            state.store(new_state, Ordering::Release);
        });
    }

    /// Calls `read` with the buffer's bytes (`None` if they are lost) if the GPU has mapped it since it was asked
    /// to, then frees it; returns whether it did. The device must have been polled for the mapping to complete.
    pub(crate) fn receive(&self, read: impl FnOnce(Option<&[u8]>)) -> bool {
        match self.state.load(Ordering::Acquire) {
            READY => {
                match self.buffer.get_mapped_range(..) {
                    Ok(bytes) => read(Some(&bytes)),
                    Err(error) => {
                        fresnel_core::debug!("readback: cannot read the mapped buffer: {error}");
                        read(None);
                    }
                }
                self.buffer.unmap();
            }
            FAILED => read(None),
            _ => return false,
        }
        self.state.store(FREE, Ordering::Release);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_padded_to_the_gpu_s_alignment() {
        let layout = ImageLayout::new(UVec2::new(4, 4), UVec2::new(3, 2), 4);
        assert_eq!(layout.row_bytes, COPY_BYTES_PER_ROW_ALIGNMENT);
        assert_eq!(
            layout.bytes(),
            2 * BufferAddress::from(COPY_BYTES_PER_ROW_ALIGNMENT)
        );
    }

    #[test]
    fn rows_come_back_without_their_padding() {
        let layout = ImageLayout::new(UVec2::ZERO, UVec2::new(2, 2), 1);
        let mut bytes = vec![9; layout.bytes() as usize];
        bytes[..2].copy_from_slice(&[1, 2]);
        let second = layout.row_bytes as usize;
        bytes[second..second + 2].copy_from_slice(&[3, 4]);
        let rows: Vec<&[u8]> = layout.rows(&bytes).collect();
        assert_eq!(rows, [&[1, 2], &[3, 4]]);
    }
}
