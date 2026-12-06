//! The textures of the sprites, uploaded to the GPU once their asset is loaded, and again once
//! it is reloaded: the images, the depth maps, the normal maps and the ORM maps.

use std::marker::PhantomData;

use fresnel_assets::{Asset, Assets, DepthMap, Handle, Image};

/// Bytes of one pixel of an [`Image`]: red, green, blue and alpha.
const RGBA_BYTES: usize = 4;
/// Index of the alpha in the bytes of a pixel.
const ALPHA: usize = 3;

/// A kind of asset the sprites draw from, and how it is uploaded to a texture.
pub(crate) trait TextureKind {
    /// The asset uploaded.
    type Asset: Asset;
    /// The label of its textures, its bind groups and its layout.
    const LABEL: &'static str;
    /// The format of its textures. A format the GPU filters is bound with a filtering sampler,
    /// after the texture; any other is read texel by texel, without one.
    const FORMAT: wgpu::TextureFormat;

    /// The width and the height of `asset`, in pixels.
    fn size(asset: &Self::Asset) -> (u32, u32);

    /// Writes the texels of `asset` into `out`, cleared first, in rows from the top, as the
    /// texture holds them.
    fn texels(asset: &Self::Asset, out: &mut Vec<u8>);
}

/// The images of the sprites: sRGB colours, filtered.
pub(crate) struct ImageKind;

impl TextureKind for ImageKind {
    type Asset = Image;
    const LABEL: &'static str = "sprite image";
    // The images are sRGB: the GPU turns them into linear colours as it samples them, so that
    // the filtering and the blending are right.
    const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

    fn size(image: &Image) -> (u32, u32) {
        (image.width(), image.height())
    }

    fn texels(image: &Image, out: &mut Vec<u8>) {
        bleed_into_transparent(image.pixels(), image.width() as usize, out);
    }
}

/// The depth maps of the sprites: 16-bit samples, read texel by texel (see `depth_map.rs`).
pub(crate) struct DepthMapKind;

impl TextureKind for DepthMapKind {
    type Asset = DepthMap;
    const LABEL: &'static str = "sprite depth map";
    // Integers: every GPU reads them exactly, which 16-bit normalised textures need a feature
    // for.
    const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R16Uint;

    fn size(map: &DepthMap) -> (u32, u32) {
        (map.width(), map.height())
    }

    fn texels(map: &DepthMap, out: &mut Vec<u8>) {
        out.clear();
        out.extend(map.samples().iter().flat_map(|sample| sample.to_le_bytes()));
    }
}

/// The normal maps of the sprites: images whose colours encode directions, linear, filtered
/// (see `material.rs`).
pub(crate) struct NormalMapKind;

impl TextureKind for NormalMapKind {
    type Asset = Image;
    const LABEL: &'static str = "sprite normal map";
    // Linear: the channels are components of a direction, not colours.
    const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

    fn size(map: &Image) -> (u32, u32) {
        ImageKind::size(map)
    }

    fn texels(map: &Image, out: &mut Vec<u8>) {
        // The filtering mixes the texels of the edge of a shape with those around it, as for the
        // images: they take the values of their neighbours.
        ImageKind::texels(map, out);
    }
}

/// The ORM maps of the sprites: images whose channels hold the ambient occlusion, the roughness
/// and the metallic, linear, filtered (see `material.rs`).
pub(crate) struct OrmMapKind;

impl TextureKind for OrmMapKind {
    type Asset = Image;
    const LABEL: &'static str = "sprite ORM map";
    // Linear: the channels are values of the material, not colours.
    const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

    fn size(map: &Image) -> (u32, u32) {
        ImageKind::size(map)
    }

    fn texels(map: &Image, out: &mut Vec<u8>) {
        ImageKind::texels(map, out);
    }
}

/// An asset uploaded to the GPU.
pub(crate) struct GpuTexture {
    /// The size of the asset, in pixels.
    pub(crate) size: (u32, u32),
    /// The texture of the asset, and its sampler if it is filtered, as the sprite shader binds
    /// them.
    pub(crate) bind_group: wgpu::BindGroup,
}

/// What the GPU holds of an asset.
enum Slot {
    /// Nothing yet: the asset is uploaded the next time a sprite draws it, if it is loaded.
    Empty,
    /// The texture of the asset.
    Ready(GpuTexture),
    /// The asset is larger than the GPU accepts: it is not drawn, and the error was logged.
    TooLarge,
}

/// The textures of the assets of one kind, indexed by the index of their handle, so that
/// finding the texture of a sprite takes no hash.
pub(crate) struct Textures<K: TextureKind> {
    slots: Vec<Slot>,
    layout: wgpu::BindGroupLayout,
    /// The sampler of the kinds the GPU filters.
    sampler: Option<wgpu::Sampler>,
    /// The largest width and height of a texture the device accepts.
    max_size: u32,
    /// The texels of the asset being uploaded, reused from one upload to the next.
    texels: Vec<u8>,
    kind: PhantomData<K>,
}

impl<K: TextureKind> Textures<K> {
    /// An empty set of textures, for `device`.
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let sample_type = K::FORMAT
            .sample_type(None, None)
            .expect("the textures of the sprites have one aspect");
        let filtered = matches!(
            sample_type,
            wgpu::TextureSampleType::Float { filterable: true }
        );
        let texture = wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let sampler = wgpu::BindGroupLayoutEntry {
            binding: 1,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let entries = if filtered {
            &[texture, sampler][..]
        } else {
            &[texture][..]
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(K::LABEL),
            entries,
        });
        // Linear filtering keeps the sprites smooth at any scale of the screen; clamping keeps the
        // pixels of one edge from bleeding into the opposite one.
        let sampler = filtered.then(|| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some(K::LABEL),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..wgpu::SamplerDescriptor::default()
            })
        });
        Self {
            slots: Vec::new(),
            layout,
            sampler,
            max_size: device.limits().max_texture_dimension_2d,
            texels: Vec::new(),
            kind: PhantomData,
        }
    }

    /// The layout of the bind group of a texture, for the pipeline of the sprites.
    pub(crate) fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    /// Forgets the textures of the assets that the last
    /// [`Assets::update`](fresnel_assets::Assets::update) reloaded, so that the sprites upload
    /// and draw their new version.
    pub(crate) fn forget_reloaded(&mut self, assets: &Assets) {
        for handle in assets.reloaded::<K::Asset>() {
            if let Some(slot) = self.slots.get_mut(handle.index() as usize) {
                *slot = Slot::Empty;
            }
        }
    }

    /// The texture of `handle`, uploaded first if its asset is loaded but not uploaded yet.
    ///
    /// Returns `None` while the asset is loading, if it failed to load, or if it is too large
    /// for the GPU.
    pub(crate) fn get_or_upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        assets: &Assets,
        handle: Handle<K::Asset>,
    ) -> Option<&GpuTexture> {
        let index = handle.index() as usize;
        if index >= self.slots.len() {
            self.slots.resize_with(index + 1, || Slot::Empty);
        }
        if matches!(self.slots[index], Slot::Empty) {
            let asset = assets.get(handle)?;
            self.slots[index] = self.upload(device, queue, handle, asset);
        }
        match &self.slots[index] {
            Slot::Ready(texture) => Some(texture),
            Slot::Empty | Slot::TooLarge => None,
        }
    }

    /// The texture uploaded for the handle of index `index`, if any.
    pub(crate) fn get(&self, index: u32) -> Option<&GpuTexture> {
        match self.slots.get(index as usize)? {
            Slot::Ready(texture) => Some(texture),
            Slot::Empty | Slot::TooLarge => None,
        }
    }

    /// Uploads `asset` to a new texture.
    fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        handle: Handle<K::Asset>,
        asset: &K::Asset,
    ) -> Slot {
        fresnel_profile::zone!("upload texture");
        let (width, height) = K::size(asset);
        if width > self.max_size || height > self.max_size {
            fresnel_log::error!(
                "{} {handle:?} is {width}×{height} pixels, larger than the {max}×{max} the GPU \
                 accepts: its sprites are not drawn",
                K::LABEL,
                max = self.max_size
            );
            return Slot::TooLarge;
        }
        let mut texels = std::mem::take(&mut self.texels);
        K::texels(asset, &mut texels);
        let texture = self.create(device, queue, (width, height), &texels);
        self.texels = texels;
        Slot::Ready(texture)
    }

    /// Creates a texture of `width` by `height` pixels holding `texels`, in rows from the top,
    /// and its bind group.
    pub(crate) fn create(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        (width, height): (u32, u32),
        texels: &[u8],
    ) -> GpuTexture {
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(K::LABEL),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: K::FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let texel_bytes = K::FORMAT
            .block_copy_size(None)
            .expect("the textures of the sprites have one aspect");
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            texels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * texel_bytes),
                rows_per_image: None,
            },
            size,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let texture_entry = wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(&view),
        };
        let entries = match &self.sampler {
            Some(sampler) => vec![
                texture_entry,
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
            None => vec![texture_entry],
        };
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(K::LABEL),
            layout: &self.layout,
            entries: &entries,
        });
        GpuTexture {
            size: (width, height),
            bind_group,
        }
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
    let Some(height) = pixels.len().checked_div(width * RGBA_BYTES) else {
        return;
    };
    for y in 0..height {
        for x in 0..width {
            let pixel = (y * width + x) * RGBA_BYTES;
            if pixels[pixel + ALPHA] != 0 {
                continue;
            }
            let mut sum = [0_u32; ALPHA];
            let mut count = 0;
            for ny in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                    let neighbour = &pixels[(ny * width + nx) * RGBA_BYTES..][..RGBA_BYTES];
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
