//! Frames copied back from the window: the image the player saw, as a texture, a few frames after it was asked
//! for. With the `dev` feature: demos compare their frames with references (docs/architecture/rendering.md#frame-capture).

use fresnel_core::math::UVec2;
use fresnel_core::warn;
use wgpu::{CommandEncoder, Device, TextureFormat};

use crate::readback::{ImageLayout, ReadbackBuffer};
use crate::texture::Texture;

/// Name of the buffer a frame is copied into, in graphics debuggers.
const LABEL: &str = "render.frame_capture";
/// Bytes of a pixel of the window's images: 8 bits for each of four channels.
const PIXEL_BYTES: u32 = 4;
/// Alpha of a captured pixel: the window shows every pixel opaque, whatever its image holds.
const OPAQUE: u8 = u8::MAX;

/// The order of the color channels in a pixel of the window's images.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChannelOrder {
    Rgba,
    Bgra,
}

impl ChannelOrder {
    /// The order of `format`'s channels, if it is one the capture reads: 8 bits each.
    fn of(format: TextureFormat) -> Option<Self> {
        match format {
            TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb => Some(Self::Rgba),
            TextureFormat::Bgra8Unorm | TextureFormat::Bgra8UnormSrgb => Some(Self::Bgra),
            _ => None,
        }
    }

    /// The pixel `bytes`, in this order, as red, green, blue and alpha, opaque.
    fn rgba(self, bytes: [u8; 4]) -> [u8; 4] {
        match self {
            Self::Rgba => [bytes[0], bytes[1], bytes[2], OPAQUE],
            Self::Bgra => [bytes[2], bytes[1], bytes[0], OPAQUE],
        }
    }
}

/// The capture asked for, the one on its way back, and the latest received.
#[derive(Default)]
pub(crate) struct FrameCapture {
    is_asked: bool,
    on_its_way: Option<SentFrame>,
    received: Option<Texture>,
}

/// A frame sent: the buffer it is copied into, how its rows lie in it, and the order of its channels.
struct SentFrame {
    buffer: ReadbackBuffer,
    layout: ImageLayout,
    order: ChannelOrder,
}

impl FrameCapture {
    /// Asks for the next frame drawn into the window to be copied back.
    pub(crate) fn ask(&mut self) {
        self.is_asked = true;
    }

    /// Records into `encoder` the copy of `image`, the window's image of the frame, of `format`, if a capture was
    /// asked for; replaces the capture on its way, if any. A format the capture cannot read is reported, and the
    /// capture forgotten.
    pub(crate) fn send(
        &mut self,
        device: &Device,
        encoder: &mut CommandEncoder,
        image: &wgpu::Texture,
        format: TextureFormat,
    ) {
        if !std::mem::take(&mut self.is_asked) {
            return;
        }
        let Some(order) = ChannelOrder::of(format) else {
            warn!("frame capture: the window's images are {format:?}, which it cannot read");
            return;
        };
        let size = UVec2::new(image.width(), image.height());
        let layout = ImageLayout::new(UVec2::ZERO, size, PIXEL_BYTES);
        let buffer = ReadbackBuffer::new(device, LABEL, layout.bytes());
        layout.copy(encoder, image, buffer.buffer());
        buffer.map_on_submit(encoder);
        self.on_its_way = Some(SentFrame {
            buffer,
            layout,
            order,
        });
    }

    /// Reads the frame on its way if the GPU has sent it back (the device must have been polled). A frame whose
    /// bytes are lost (GPU lost) is reported.
    pub(crate) fn receive(&mut self) {
        let Some(sent) = &self.on_its_way else {
            return;
        };
        let mut received = None;
        let is_back = sent.buffer.receive(|bytes| match bytes {
            Some(bytes) => received = Some(image(sent.layout, sent.order, bytes)),
            None => warn!("frame capture: the frame was lost on its way back"),
        });
        if is_back {
            self.on_its_way = None;
            self.received = received.or(self.received.take());
        }
    }

    /// The latest frame received, once.
    pub(crate) fn take(&mut self) -> Option<Texture> {
        self.received.take()
    }
}

/// The image `bytes` hold, laid out as `layout` says, its channels in `order`.
fn image(layout: ImageLayout, order: ChannelOrder, bytes: &[u8]) -> Texture {
    let pixels: Vec<[u8; 4]> = layout
        .rows(bytes)
        .flat_map(|row| row.as_chunks::<{ PIXEL_BYTES as usize }>().0)
        .map(|pixel| order.rgba(*pixel))
        .collect();
    let width = layout.size.x;
    Texture::from_fn(width, layout.size.y, |x, y| {
        pixels[(y * width + x) as usize]
    })
    .expect("the window's size is one a texture holds")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eight_bit_formats_are_read_in_their_order() {
        assert_eq!(
            ChannelOrder::of(TextureFormat::Bgra8UnormSrgb),
            Some(ChannelOrder::Bgra)
        );
        assert_eq!(
            ChannelOrder::of(TextureFormat::Rgba8Unorm),
            Some(ChannelOrder::Rgba)
        );
        assert_eq!(ChannelOrder::of(TextureFormat::Rgb10a2Unorm), None);
    }

    #[test]
    fn pixels_come_back_as_red_green_blue_opaque() {
        let layout = ImageLayout::new(UVec2::ZERO, UVec2::new(2, 1), PIXEL_BYTES);
        let mut bytes = vec![0; layout.bytes() as usize];
        bytes[..8].copy_from_slice(&[1, 2, 3, 0, 4, 5, 6, 0]);
        let texture = image(layout, ChannelOrder::Bgra, &bytes);
        assert_eq!((texture.width(), texture.height()), (2, 1));
        assert_eq!(texture.bytes(), [3, 2, 1, OPAQUE, 6, 5, 4, OPAQUE]);
    }
}
