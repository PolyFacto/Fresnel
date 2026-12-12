//! Vertex, index and storage buffers refilled every frame, grown when the frame's items outgrow them.

use std::marker::PhantomData;
use std::mem::size_of;
use std::time::Duration;

use bytemuck::Pod;
use fresnel_core::log::Level;
use fresnel_core::{debug, log_every};
use wgpu::{BufferAddress, BufferDescriptor, BufferSlice, BufferUsages, Device, Queue};

/// Interval between two warnings that a frame's items do not fit in the GPU's largest buffer, which may repeat
/// every frame.
const OVERFLOW_REPORT_INTERVAL: Duration = Duration::from_secs(1);

/// What a [`FrameBuffer`] holds, for its GPU label and its messages.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BufferContents {
    /// Name of the buffer in graphics debuggers.
    pub(crate) label: &'static str,
    /// What the items are, plural, for messages: "sprites".
    pub(crate) items: &'static str,
    /// Items the buffer holds at first.
    pub(crate) initial_capacity: usize,
    /// Items only drawn together (2 for the ends of a segment): the buffer never keeps part of a group.
    pub(crate) group_len: usize,
    /// What the buffer is bound as: [`BufferUsages::VERTEX`], [`BufferUsages::INDEX`] or
    /// [`BufferUsages::STORAGE`].
    pub(crate) usage: BufferUsages,
}

/// A vertex, index or storage buffer of items `T`, refilled every frame.
///
/// It starts at [`BufferContents::initial_capacity`] items and doubles when a frame's items outgrow it, so that
/// it stops growing (and allocating) once it fits the busiest frame. Beyond the largest buffer the GPU accepts,
/// the last items are left out, with a warning.
pub(crate) struct FrameBuffer<T> {
    contents: BufferContents,
    buffer: wgpu::Buffer,
    /// Items `buffer` can hold.
    capacity: usize,
    /// Items copied for the frame.
    len: u32,
    items: PhantomData<T>,
}

impl<T: Pod> FrameBuffer<T> {
    /// Bytes of an item.
    const ITEM_SIZE: BufferAddress = size_of::<T>() as BufferAddress;

    pub(crate) fn new(device: &Device, contents: BufferContents) -> Self {
        Self {
            contents,
            buffer: create_buffer(device, contents, contents.initial_capacity, Self::ITEM_SIZE),
            capacity: contents.initial_capacity,
            len: 0,
            items: PhantomData,
        }
    }

    /// Copies the frame's `items` to the GPU, growing the buffer if they do not fit; returns how many it holds.
    /// Beyond the largest buffer the GPU accepts, the last items are left out, with a warning.
    pub(crate) fn write(&mut self, device: &Device, queue: &Queue, items: &[T]) -> u32 {
        let max_len = self.max_len(device);
        let items = if items.len() > max_len {
            log_every!(
                OVERFLOW_REPORT_INTERVAL,
                Level::Warn,
                "{} {}, only the first {} drawn: the GPU takes no more",
                items.len(),
                self.contents.items,
                max_len
            );
            &items[..max_len]
        } else {
            items
        };
        if items.len() > self.capacity {
            self.capacity = items.len().next_power_of_two().min(max_len);
            debug!(
                "{} buffer grown to {} {}",
                self.contents.label, self.capacity, self.contents.items
            );
            self.buffer = create_buffer(device, self.contents, self.capacity, Self::ITEM_SIZE);
        }
        self.len = u32::try_from(items.len()).expect("capped by `max_len`");
        if !items.is_empty() {
            queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(items));
        }
        self.len
    }

    /// Items copied for the frame.
    pub(crate) fn len(&self) -> u32 {
        self.len
    }

    /// The buffer, to bind as a storage buffer: made again when it grows, so its bind groups too.
    pub(crate) fn buffer(&self) -> &wgpu::Buffer {
        &self.buffer
    }

    /// The whole buffer, to bind as a vertex or index buffer.
    pub(crate) fn slice(&self) -> BufferSlice<'_> {
        self.buffer.slice(..)
    }

    /// The most items a buffer of `device` holds, in whole groups, that a draw can count.
    fn max_len(&self, device: &Device) -> usize {
        max_len(
            device.limits().max_buffer_size,
            Self::ITEM_SIZE,
            self.contents.group_len,
        )
    }
}

/// The most items of `item_size` bytes a buffer of at most `max_buffer_size` bytes holds, in whole groups of
/// `group_len` items, that a draw can count (`u32`).
fn max_len(max_buffer_size: u64, item_size: BufferAddress, group_len: usize) -> usize {
    let max = (max_buffer_size / item_size).min(u64::from(u32::MAX));
    let max = usize::try_from(max).unwrap_or(usize::MAX);
    max - max % group_len
}

/// A buffer holding `contents`, of `capacity` items of `item_size` bytes.
fn create_buffer(
    device: &Device,
    contents: BufferContents,
    capacity: usize,
    item_size: BufferAddress,
) -> wgpu::Buffer {
    device.create_buffer(&BufferDescriptor {
        label: Some(contents.label),
        size: capacity as BufferAddress * item_size,
        usage: contents.usage | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The largest buffer at the WebGPU default limits: 256 MiB.
    const DEFAULT_MAX_BUFFER_SIZE: u64 = 256 << 20;

    #[test]
    fn the_largest_buffer_holds_whole_groups() {
        assert_eq!(max_len(DEFAULT_MAX_BUFFER_SIZE, 24, 2) % 2, 0);
        assert_eq!(max_len(100, 24, 2), 4);
        assert_eq!(max_len(100, 24, 1), 4);
        assert_eq!(max_len(100, 10, 3), 9);
    }

    #[test]
    fn a_draw_counts_every_item() {
        assert_eq!(max_len(u64::MAX, 1, 1), u32::MAX as usize);
    }
}
