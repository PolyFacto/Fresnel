//! The images an interface draws with, on the GPU, by the number it gave them.

use std::collections::HashMap;
use std::time::Duration;

use fresnel_core::log::Level;
use fresnel_core::math::UVec2;
use fresnel_core::{debug, log_every};
use wgpu::{
    BindGroup, BindGroupLayout, Device, Extent3d, Origin3d, Queue, Sampler, TexelCopyBufferLayout,
    TexelCopyTextureInfo, Texture, TextureAspect, TextureDescriptor, TextureDimension,
    TextureFormat, TextureUsages, TextureViewDescriptor,
};

use crate::gpu_textures::create_bind_group;
use crate::ui::{UiFilter, UiImage, UiTextureChange};

/// Bytes of a pixel of an interface's image: red, green, blue, alpha.
const BYTES_PER_PIXEL: u32 = 4;
/// Format of an interface's images: 8 bits per channel, colors sRGB-encoded, decoded when the shader reads them.
const FORMAT: TextureFormat = TextureFormat::Rgba8UnormSrgb;
/// Interval between two reports of a change that cannot be applied, which may repeat every frame.
const REJECTED_REPORT_INTERVAL: Duration = Duration::from_secs(1);

/// An interface's image on the GPU.
struct UiGpuImage {
    texture: Texture,
    bind_group: BindGroup,
}

/// Every image an interface gave, on the GPU.
pub(super) struct UiImages {
    /// How the UI shader declares its texture: a [`GpuTextures::layout`](crate::gpu_textures::GpuTextures::layout).
    layout: BindGroupLayout,
    linear: Sampler,
    nearest: Sampler,
    images: HashMap<u64, UiGpuImage>,
}

impl UiImages {
    /// No image yet, bound through `layout` and read through `linear` or `nearest`, as each image says.
    pub(super) fn new(layout: BindGroupLayout, linear: Sampler, nearest: Sampler) -> Self {
        Self {
            layout,
            linear,
            nearest,
            images: HashMap::new(),
        }
    }

    /// The bind group of the image numbered `id`, if the interface gave it.
    pub(super) fn get(&self, id: u64) -> Option<&BindGroup> {
        self.images.get(&id).map(|image| &image.bind_group)
    }

    /// The sampler reading pixels as `filter` says.
    pub(super) fn sampler(&self, filter: UiFilter) -> &Sampler {
        match filter {
            UiFilter::Linear => &self.linear,
            UiFilter::Nearest => &self.nearest,
        }
    }

    /// Applies the images `changes` set, before the frame draws with them. A change that cannot be applied (its
    /// pixels do not fill its size, a part of an image never given or reaching outside it) is left out, with a
    /// warning.
    pub(super) fn apply_sets(
        &mut self,
        device: &Device,
        queue: &Queue,
        changes: &[UiTextureChange],
    ) {
        for change in changes {
            let UiTextureChange::Set { id, origin, image } = change else {
                continue;
            };
            if image.pixels.len() != pixel_bytes(image.size) {
                reject(*id, "its pixels do not fill its size");
                continue;
            }
            match origin {
                None => {
                    let texture = create_texture(device, image.size);
                    write_pixels(queue, &texture, UVec2::ZERO, image);
                    let view = texture.create_view(&TextureViewDescriptor::default());
                    let bind_group =
                        create_bind_group(device, &self.layout, self.sampler(image.filter), &view);
                    debug!("interface image {id}: {}×{} px", image.size.x, image.size.y);
                    self.images.insert(
                        *id,
                        UiGpuImage {
                            texture,
                            bind_group,
                        },
                    );
                }
                Some(origin) => match self.images.get(id) {
                    Some(gpu) if fits(*origin, image.size, gpu.texture.size()) => {
                        write_pixels(queue, &gpu.texture, *origin, image);
                    }
                    Some(_) => reject(*id, "the part reaches outside the image"),
                    None => reject(*id, "a part of an image never given"),
                },
            }
        }
    }

    /// Forgets the images `changes` free, once the frame drew with them.
    pub(super) fn apply_frees(&mut self, changes: &[UiTextureChange]) {
        for change in changes {
            if let UiTextureChange::Free(id) = change {
                self.images.remove(id);
            }
        }
    }
}

/// Bytes of the pixels of an image of `size`.
fn pixel_bytes(size: UVec2) -> usize {
    (size.x as usize) * (size.y as usize) * BYTES_PER_PIXEL as usize
}

/// Whether a part of `size` pixels from `origin` lies inside a texture of `extent`.
fn fits(origin: UVec2, size: UVec2, extent: Extent3d) -> bool {
    let end = origin.saturating_add(size);
    end.x <= extent.width && end.y <= extent.height
}

fn reject(id: u64, reason: &str) {
    log_every!(
        REJECTED_REPORT_INTERVAL,
        Level::Warn,
        "interface image {id} not changed: {reason}"
    );
}

/// An interface's image of `size` pixels (at least one a side), its pixels to be written.
fn create_texture(device: &Device, size: UVec2) -> Texture {
    let size = size.max(UVec2::ONE);
    device.create_texture(&TextureDescriptor {
        label: Some("render.ui.image"),
        size: Extent3d {
            width: size.x,
            height: size.y,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: FORMAT,
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

/// Writes the pixels of `image` into `texture`, from `origin`.
fn write_pixels(queue: &Queue, texture: &Texture, origin: UVec2, image: &UiImage) {
    if image.size.x == 0 || image.size.y == 0 {
        return;
    }
    queue.write_texture(
        TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: Origin3d {
                x: origin.x,
                y: origin.y,
                z: 0,
            },
            aspect: TextureAspect::All,
        },
        &image.pixels,
        TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(image.size.x * BYTES_PER_PIXEL),
            rows_per_image: Some(image.size.y),
        },
        Extent3d {
            width: image.size.x,
            height: image.size.y,
            depth_or_array_layers: 1,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXTENT: Extent3d = Extent3d {
        width: 64,
        height: 32,
        depth_or_array_layers: 1,
    };

    #[test]
    fn a_part_fits_up_to_the_edges() {
        assert!(fits(UVec2::new(60, 30), UVec2::new(4, 2), EXTENT));
        assert!(!fits(UVec2::new(61, 30), UVec2::new(4, 2), EXTENT));
        assert!(!fits(UVec2::new(0, 31), UVec2::new(1, 2), EXTENT));
        assert!(!fits(UVec2::MAX, UVec2::ONE, EXTENT), "no overflow");
    }

    #[test]
    fn pixels_take_four_bytes() {
        assert_eq!(pixel_bytes(UVec2::new(3, 2)), 24);
    }
}
