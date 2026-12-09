//! Results the GPU sends back to the CPU without anyone waiting: at the end of a frame, the GPU copies a small
//! buffer into one of a ring of readback buffers, which it maps once it has finished the frame; a later frame
//! reads it. Results arrive a few frames late, and a frame that finds every buffer still on its way sends none.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use wgpu::{Buffer, BufferAddress, BufferDescriptor, BufferUsages, CommandEncoder, MapMode};

/// Frames whose results can be on their way back at once. The GPU runs up to two frames behind the CPU (frames
/// in flight), and a buffer is mapped at the first poll after the GPU finishes its frame: four leave a margin.
pub(crate) const READBACK_SLOTS: usize = 4;

/// Where a readback buffer stands, in [`Slot::state`].
const FREE: u8 = 0;
/// Its frame was submitted; the GPU maps the buffer once the frame is done.
const IN_FLIGHT: u8 = 1;
/// Mapped: its bytes can be read.
const READY: u8 = 2;
/// The mapping failed (GPU lost): its bytes are lost.
const FAILED: u8 = 3;

/// A ring of [`READBACK_SLOTS`] readback buffers, used in turn, one per frame sending results.
pub(crate) struct Readback {
    slots: [Slot; READBACK_SLOTS],
    /// The slot of the frame being recorded.
    next: usize,
}

/// A readback buffer and where it stands.
struct Slot {
    buffer: Buffer,
    /// [`FREE`], [`IN_FLIGHT`], [`READY`] or [`FAILED`]; set to the last two by the GPU's mapping callback.
    state: Arc<AtomicU8>,
}

impl Readback {
    /// A ring of buffers of `size` bytes, named `label` in graphics debuggers.
    pub(crate) fn new(device: &wgpu::Device, label: &str, size: BufferAddress) -> Self {
        Self {
            slots: std::array::from_fn(|_| Slot {
                buffer: device.create_buffer(&BufferDescriptor {
                    label: Some(label),
                    size,
                    usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
                state: Arc::new(AtomicU8::new(FREE)),
            }),
            next: 0,
        }
    }

    /// The slot the frame being recorded sends its results through, if it is free: its index, from 0 to
    /// [`READBACK_SLOTS`].
    pub(crate) fn free_slot(&self) -> Option<usize> {
        (self.slots[self.next].state.load(Ordering::Acquire) == FREE).then_some(self.next)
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
        encoder.copy_buffer_to_buffer(source, 0, &slot.buffer, 0, size);
        slot.state.store(IN_FLIGHT, Ordering::Release);
        let state = Arc::clone(&slot.state);
        encoder.map_buffer_on_submit(&slot.buffer, MapMode::Read, .., move |result| {
            let new_state = if result.is_ok() { READY } else { FAILED };
            state.store(new_state, Ordering::Release);
        });
        self.next = (self.next + 1) % READBACK_SLOTS;
    }

    /// Calls `read` for each slot the GPU has finished with since the previous call, from the oldest frame to the
    /// newest, with its index and its bytes (`None` if they are lost), then frees it. The device must have been
    /// polled for the mappings to complete.
    pub(crate) fn receive(&mut self, mut read: impl FnMut(usize, Option<&[u8]>)) {
        for offset in 0..READBACK_SLOTS {
            let index = (self.next + offset) % READBACK_SLOTS;
            let slot = &self.slots[index];
            match slot.state.load(Ordering::Acquire) {
                READY => {
                    match slot.buffer.get_mapped_range(..) {
                        Ok(bytes) => read(index, Some(&bytes)),
                        Err(error) => {
                            fresnel_core::debug!(
                                "readback: cannot read the mapped buffer: {error}"
                            );
                            read(index, None);
                        }
                    }
                    slot.buffer.unmap();
                }
                FAILED => read(index, None),
                _ => continue,
            }
            slot.state.store(FREE, Ordering::Release);
        }
    }
}
