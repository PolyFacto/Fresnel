//! The textures of the images of the sprites, uploaded to the GPU once loaded, and again once
//! reloaded.

use fresnel_assets::{Assets, Handle, Image};
use fresnel_math::Vec2;

use crate::view::size_to_vec2;

/// Bytes of one pixel of an [`Image`]: red, green, blue and alpha.
const RGBA_BYTES: u32 = 4;
/// Index of the alpha in the bytes of a pixel.
const ALPHA: usize = 3;

/// An image uploaded to the GPU.
pub(crate) struct GpuImage {
    /// The size of the image, in pixels.
    pub(crate) size: Vec2,
    /// The texture of the image and its sampler, as the sprite shader binds them.
    pub(crate) bind_group: wgpu::BindGroup,
}

/// What the GPU holds of an image.
enum Slot {
    /// Nothing yet: the image is uploaded the next time a sprite draws it, if it is loaded.
    Empty,
    /// The texture of the image.
    Ready(GpuImage),
    /// The image is larger than the GPU accepts: it is not drawn, and the error was logged.
    TooLarge,
}

/// The textures of the images of the sprites, indexed by the index of their handle, so that
/// finding the texture of a sprite takes no hash.
pub(crate) struct Textures {
    slots: Vec<Slot>,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// The largest width and height of a texture the device accepts.
    max_size: u32,
    /// The pixels of the image being uploaded, reused from one upload to the next.
    pixels: Vec<u8>,
}

impl Textures {
    /// An empty set of textures, for `device`.
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sprite image"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        // Linear filtering keeps the sprites smooth at any scale of the screen; clamping keeps the
        // pixels of one edge from bleeding into the opposite one.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sprite image"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..wgpu::SamplerDescriptor::default()
        });
        Self {
            slots: Vec::new(),
            layout,
            sampler,
            max_size: device.limits().max_texture_dimension_2d,
            pixels: Vec::new(),
        }
    }

    /// The layout of the bind group of a texture, for the pipeline of the sprites.
    pub(crate) fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    /// Forgets the textures of the images that the last
    /// [`Assets::update`](fresnel_assets::Assets::update) reloaded, so that the sprites upload
    /// and draw their new version.
    pub(crate) fn forget_reloaded(&mut self, assets: &Assets) {
        for handle in assets.reloaded::<Image>() {
            if let Some(slot) = self.slots.get_mut(handle.index() as usize) {
                *slot = Slot::Empty;
            }
        }
    }

    /// The texture of `handle`, uploaded first if its image is loaded but not uploaded yet.
    ///
    /// Returns `None` while the image is loading, if it failed to load, or if it is too large for
    /// the GPU.
    pub(crate) fn get_or_upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        assets: &Assets,
        handle: Handle<Image>,
    ) -> Option<&GpuImage> {
        let index = handle.index() as usize;
        if index >= self.slots.len() {
            self.slots.resize_with(index + 1, || Slot::Empty);
        }
        if matches!(self.slots[index], Slot::Empty) {
            let image = assets.get(handle)?;
            self.slots[index] = self.upload(device, queue, handle, image);
        }
        match &self.slots[index] {
            Slot::Ready(image) => Some(image),
            Slot::Empty | Slot::TooLarge => None,
        }
    }

    /// The texture uploaded for the handle of index `index`, if any.
    pub(crate) fn get(&self, index: u32) -> Option<&GpuImage> {
        match self.slots.get(index as usize)? {
            Slot::Ready(image) => Some(image),
            Slot::Empty | Slot::TooLarge => None,
        }
    }

    /// Uploads `image` to a new texture.
    fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        handle: Handle<Image>,
        image: &Image,
    ) -> Slot {
        fresnel_profile::zone!("upload image");
        let (width, height) = (image.width(), image.height());
        if width > self.max_size || height > self.max_size {
            fresnel_log::error!(
                "image {handle:?} is {width}×{height} pixels, larger than the {max}×{max} the GPU \
                 accepts: its sprites are not drawn",
                max = self.max_size
            );
            return Slot::TooLarge;
        }
        bleed_into_transparent(image.pixels(), width as usize, &mut self.pixels);
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sprite image"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            // The images are sRGB: the GPU turns them into linear colours as it samples them,
            // so that the filtering and the blending are right.
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &self.pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * RGBA_BYTES),
                rows_per_image: None,
            },
            size,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sprite image"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        Slot::Ready(GpuImage {
            size: size_to_vec2((width, height)),
            bind_group,
        })
    }
}

/// Copies the RGBA `pixels` of an image `width` pixels wide into `out`, giving each fully
/// transparent pixel next to a visible one the mean colour of its visible neighbours.
///
/// The filtering mixes each pixel with its neighbours, transparent ones included. A transparent
/// pixel keeps the colour the file gives it, often black or white, which would show as a dark
/// or light fringe around the sprite. With the colour of its neighbours, the edge fades out in
/// its own colour. The transparent pixels stay transparent.
fn bleed_into_transparent(pixels: &[u8], width: usize, out: &mut Vec<u8>) {
    out.clear();
    out.extend_from_slice(pixels);
    let pixel_bytes = RGBA_BYTES as usize;
    let Some(height) = pixels.len().checked_div(width * pixel_bytes) else {
        return;
    };
    for y in 0..height {
        for x in 0..width {
            let pixel = (y * width + x) * pixel_bytes;
            if pixels[pixel + ALPHA] != 0 {
                continue;
            }
            let mut sum = [0_u32; ALPHA];
            let mut count = 0;
            for ny in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                    let neighbour = &pixels[(ny * width + nx) * pixel_bytes..][..pixel_bytes];
                    if neighbour[ALPHA] != 0 {
                        for (total, &channel) in sum.iter_mut().zip(neighbour) {
                            *total += u32::from(channel);
                        }
                        count += 1;
                    }
                }
            }
            for (channel, total) in out[pixel..pixel + ALPHA].iter_mut().zip(sum) {
                if let Some(mean) = total.checked_div(count) {
                    *channel = u8::try_from(mean).expect("a mean of bytes fits a byte");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transparent_pixels_take_the_colour_of_their_visible_neighbours() {
        #[rustfmt::skip]
        let pixels = [
            200, 0, 0, 255,   0, 0, 0, 0,   0, 0, 0, 0,
            0, 0, 0, 0,       0, 0, 0, 0,   0, 0, 0, 0,
            0, 100, 0, 128,   0, 0, 0, 0,   9, 9, 9, 0,
        ];
        let mut out = Vec::new();
        bleed_into_transparent(&pixels, 3, &mut out);
        #[rustfmt::skip]
        let expected = [
            200, 0, 0, 255,   200, 0, 0, 0,   0, 0, 0, 0,
            100, 50, 0, 0,    100, 50, 0, 0,  0, 0, 0, 0,
            0, 100, 0, 128,   0, 100, 0, 0,   9, 9, 9, 0,
        ];
        assert_eq!(out, expected);
    }

    #[test]
    fn visible_pixels_are_kept() {
        let pixels = [10, 20, 30, 1, 40, 50, 60, 255];
        let mut out = vec![7; 3];
        bleed_into_transparent(&pixels, 2, &mut out);
        assert_eq!(out, pixels);
    }
}
